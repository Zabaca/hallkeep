use proptest::prelude::*;
use serde_json::{Value, json};

use super::*;
use crate::Differs;

/// Ids by a number that a test can read.
fn id(number: u128) -> Value {
    json!(Uuid::from_u128(number))
}

const SIGN_IN: u128 = 900;
const CONSENT: u128 = 901;
const APP: u128 = 1000;

fn read<T: serde::de::DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).unwrap()
}

fn user(number: i64, groups: &[u128]) -> crate::theirs::User {
    read(json!({
        "pk": number, "uuid": id(number.unsigned_abs().into()), "uid": format!("hash-{number}"),
        "username": format!("person{number}"), "name": "", "email": format!("person{number}@example.com"),
        "is_active": true, "date_joined": "2026-01-01T09:00:00Z", "type": "internal", "attributes": {}, "password_locked": false,
        "groups": groups.iter().map(|group| id(*group)).collect::<Vec<_>>(),
    }))
}

fn group(number: u128, above: &[u128]) -> crate::theirs::Group {
    let above: Vec<_> = above.iter().map(|group| id(*group)).collect();
    read(
        json!({ "pk": id(number), "name": format!("Group {number}"), "is_superuser": false, "parents": above, "attributes": {} }),
    )
}

/// A link, named app0 and so on. What is bound to it names it by its number and 1000.
fn link(number: u128, mode: &str) -> Application {
    read(json!({
        "pk": id(number), "pbm_uuid": id(APP + number), "name": format!("App {number}"),
        "slug": format!("app{number}"), "policy_engine_mode": mode, "meta_launch_url": "",
        "provider": null, "provider_obj": null, "backchannel_providers_obj": [], "meta_hide": false,
    }))
}

fn provider(kind: &str) -> Value {
    json!({
        "pk": 1, "verbose_name": "Some kind", "meta_model_name": kind, "authentication_flow": null,
        "authorization_flow": id(CONSENT), "property_mappings": [],
    })
}

fn signed_in_to(number: u128) -> Application {
    let provider = provider("authentik_providers_oauth2.oauth2provider");
    Application {
        provider_obj: read(provider),
        ..link(number, "any")
    }
}

fn binding(number: u128, target: u128, what: &Value) -> Binding {
    let mut all = json!({
        "pk": id(5000 + number), "target": id(target), "policy": null, "group": null, "user": null,
        "negate": false, "enabled": true, "dry_run": false, "expiring": false, "expires": null,
        "order": number, "timeout": 30, "failure_result": false,
    });
    let what = what.as_object().unwrap().clone();
    all.as_object_mut().unwrap().extend(what);
    read(all)
}

fn stage(number: u128, flow: u128, kind: &str) -> StageBinding {
    read(json!({
        "pk": id(6000 + number), "policybindingmodel_ptr_id": id(7000 + number), "target": id(flow),
        "stage": id(8000 + number), "order": number,
        "stage_obj": { "name": format!("Stage {number}"), "verbose_name": "Kind", "meta_model_name": kind },
    }))
}

fn flow(number: u128, slug: &str, designation: &str, authentication: &str) -> Flow {
    read(json!({
        "pk": id(number), "policybindingmodel_ptr_id": id(number + 50), "name": slug, "slug": slug,
        "designation": designation, "authentication": authentication, "title": "", "policies": [],
    }))
}

/// An authentik with its own two flows, as they are from the beginning.
fn theirs() -> Theirs {
    let oauth2 = json!({
        "pk": 1, "client_type": "confidential", "client_id": "app",
        "redirect_uris": [{
            "matching_mode": "strict", "url": "https://app.example.com/in", "redirect_uri_type": "authorization",
        }],
        "sub_mode": "hashed_user_id", "logout_uri": "", "logout_method": "backchannel",
        "include_claims_in_id_token": true, "grant_types": ["authorization_code", "refresh_token"],
        "signing_key": id(1), "encryption_key": null, "issuer_mode": "per_provider",
        "jwt_federation_sources": [], "jwt_federation_providers": [],
    });
    Theirs {
        version: "2026.11.1".to_owned(),
        flows: vec![
            flow(SIGN_IN, "sign-in", "authentication", "none"),
            flow(CONSENT, "consent", "authorization", "require_authenticated"),
        ],
        stages: vec![
            stage(
                1,
                SIGN_IN,
                "authentik_stages_identification.identificationstage",
            ),
            stage(2, SIGN_IN, "authentik_stages_password.passwordstage"),
            stage(
                3,
                SIGN_IN,
                "authentik_stages_authenticator_validate.authenticatorvalidatestage",
            ),
            stage(4, SIGN_IN, "authentik_stages_user_login.userloginstage"),
            stage(5, CONSENT, "authentik_stages_consent.consentstage"),
        ],
        validate: vec![read(
            json!({ "pk": id(8003), "not_configured_action": "skip" }),
        )],
        policies: vec![read(
            json!({ "pk": id(1), "name": "By code", "verbose_name": "Expression Policy" }),
        )],
        brands: vec![read(
            json!({ "brand_uuid": id(1), "default": true, "flow_authentication": id(SIGN_IN), "attributes": {} }),
        )],
        oauth2: vec![read(oauth2)],
        ..Theirs::default()
    }
}

fn judged(theirs: &Theirs) -> Moving {
    judge(theirs, &[]).unwrap()
}

fn who(moving: &Moving, app: &str) -> Vec<i64> {
    let app = &moving.apps[&TheirApp(app.to_owned())];
    app.access
        .who(&moving.groups)
        .into_iter()
        .map(|person| person.0)
        .collect()
}

fn because(moving: &Moving, app: &str) -> Vec<Condition> {
    match &moving.apps[&TheirApp(app.to_owned())].access {
        Access::Nobody { because, .. } => because.clone(),
        other => panic!("it is not for nobody: {other:?}"),
    }
}

/// Three groups below each other, 1 above 2 above 3, one person in each, and a fourth in none.
fn three_deep() -> Theirs {
    Theirs {
        groups: vec![group(1, &[]), group(2, &[1]), group(3, &[2])],
        users: vec![user(1, &[1]), user(2, &[2]), user(3, &[3]), user(4, &[])],
        ..theirs()
    }
}

fn with(mode: &str, bound: &[Value]) -> Theirs {
    let bindings = bound.iter().enumerate();
    Theirs {
        applications: vec![link(0, mode)],
        bindings: bindings
            .map(|(number, what)| binding(number as u128, APP, what))
            .collect(),
        ..three_deep()
    }
}

#[test]
fn a_group_opens_an_app_for_those_below_it_and_nobody_is_moved_up() {
    let moving = judged(&with("any", &[json!({ "group": id(2) })]));
    assert_eq!(who(&moving, "app0"), [2, 3]);
    let above = &moving.groups[&TheirGroup(Uuid::from_u128(2))];
    assert_eq!(above.members, BTreeSet::from([TheirPerson(2)]));
    let below: Vec<_> = moving
        .left
        .iter()
        .filter(|left| matches!(left.why, Why::Below(_)))
        .collect();
    assert_eq!(below.len(), 2);
    assert!(below[0].why.to_string().contains("\"Group 1\""));
}

#[test]
fn what_does_not_count_there_does_not_close_it_and_is_not_let_in_by() {
    let off = json!({ "group": id(3), "enabled": false });
    let dry = json!({ "user": 4, "dry_run": true });
    // With nothing left it is open to everybody.
    let moving = judged(&with("any", &[off.clone(), dry.clone()]));
    assert_eq!(who(&moving, "app0"), [1, 2, 3, 4]);
    assert!(matches!(
        moving.apps[&TheirApp("app0".to_owned())].access,
        Access::Made {
            from: Frozen::OpenToAll,
            ..
        }
    ));
    let moving = judged(&with("any", &[off, dry, json!({ "user": 1 })]));
    assert_eq!(who(&moving, "app0"), [1]);
}

#[test]
fn an_app_with_a_policy_is_for_nobody_and_names_those_who_surely_could() {
    let bound = [json!({ "policy": id(1) }), json!({ "group": id(2) })];
    let moving = judged(&with("any", &bound));
    assert_eq!(who(&moving, "app0"), Vec::<i64>::new());
    let policy = Condition::Policy {
        called: "By code".to_owned(),
        kind: "Expression Policy".to_owned(),
    };
    assert_eq!(because(&moving, "app0"), [policy]);
    let surely = |moving: &Moving| match &moving.apps[&TheirApp("app0".to_owned())].access {
        Access::Nobody { surely, .. } => surely.len(),
        _ => panic!("it is open"),
    };
    // The group and the one below it.
    assert_eq!(surely(&moving), 2);
    // Where all have to say yes, the group alone is not enough.
    let moving = judged(&with("all", &bound));
    assert_eq!(who(&moving, "app0"), Vec::<i64>::new());
    assert_eq!(surely(&moving), 0);
}

#[test]
fn what_is_new_or_ends_or_names_nothing_is_for_nobody() {
    let in_group = json!({ "group": id(1) });
    let odd = [
        json!({ "group": id(1), "expiring": true }),
        json!({ "group": id(1), "expires": "2027-01-01T00:00:00Z" }),
        json!({ "group": id(1), "only_on_mondays": true }),
        json!({ "group": id(1), "user": 1 }),
        json!({}),
        json!({ "policy": id(77) }),
    ];
    for odd in odd {
        for mode in ["any", "all"] {
            for bound in [vec![odd.clone()], vec![in_group.clone(), odd.clone()]] {
                let moving = judged(&with(mode, &bound));
                assert!(who(&moving, "app0").is_empty(), "{mode} {bound:?}");
                assert_eq!(because(&moving, "app0").len(), 1);
            }
        }
    }
    let moving = judged(&with("most", &[in_group]));
    assert_eq!(
        because(&moving, "app0"),
        [Condition::Unknown("most".to_owned())]
    );
    let mut theirs = with("any", &[]);
    theirs.applications = vec![read(json!({
        "pk": id(0), "pbm_uuid": id(APP), "name": "App", "slug": "app0", "policy_engine_mode": "any",
        "meta_launch_url": "", "provider_obj": null, "backchannel_providers_obj": [], "locked": true,
    }))];
    let moving = judged(&theirs);
    assert_eq!(
        because(&moving, "app0"),
        [Condition::Unknown("locked".to_owned())]
    );
}

#[test]
fn whoever_cannot_sign_in_there_does_not_come() {
    let mut theirs = with("any", &[json!({ "group": id(1) })]);
    theirs.users[0].is_active = false;
    theirs.users[1].kind = "service_account".to_owned();
    theirs.users[2].kind = "something_new".to_owned();
    let moving = judged(&theirs);
    assert_eq!(who(&moving, "app0"), Vec::<i64>::new());
    assert_eq!(moving.people.keys().collect::<Vec<_>>(), [&TheirPerson(4)]);
    assert!(moving.groups.values().all(|group| group.members.is_empty()));
    let left = |why: &Why| moving.left.iter().filter(|left| left.why == *why).count();
    assert_eq!((left(&Why::Disabled), left(&Why::Program)), (1, 2));
    // By name too, and when the app is open to all.
    theirs.bindings = vec![binding(0, APP, &json!({ "user": 1 }))];
    assert_eq!(who(&judged(&theirs), "app0"), Vec::<i64>::new());
    theirs.bindings.clear();
    assert_eq!(who(&judged(&theirs), "app0"), [4]);
}

#[test]
fn two_with_one_address_stop_the_move() {
    let mut theirs = with("any", &[]);
    theirs.users[0].email = "Robin@Example.com".to_owned();
    theirs.users[1].email = "robin@example.com".to_owned();
    theirs.users[2].email = "\"odd one\"@example.com".to_owned();
    let moving = judged(&theirs);
    let stops: Vec<_> = moving.stopped_by().collect();
    assert_eq!(stops.len(), 1);
    assert_eq!(
        stops[0].why,
        Why::SameAddress(vec![TheirPerson(1), TheirPerson(2)])
    );
    assert_eq!(moving.people[&TheirPerson(3)].address, None);
    // One of them who left does not count.
    theirs.users[0].is_active = false;
    assert_eq!(judged(&theirs).stopped_by().count(), 0);
}

/// Everybody can open the app, by a flow of its own and one to sign in with.
fn behind_flows() -> Theirs {
    Theirs {
        applications: vec![signed_in_to(0)],
        ..three_deep()
    }
}

#[test]
fn flows_as_every_authentik_has_them_close_nothing() {
    let mut theirs = behind_flows();
    // Whether a password and a second step are asked for is worked out by code from the beginning.
    let by_code = json!({ "policy": id(1) });
    theirs.bindings = vec![binding(1, 6002, &by_code), binding(2, 6003, &by_code)];
    assert_eq!(judged(&theirs).gates, []);
    // Whoever is not signed in yet: that is everybody who comes to sign in.
    theirs.flows[0].authentication = "require_unauthenticated".to_owned();
    let moving = judged(&theirs);
    assert_eq!(moving.gates, []);
    assert_eq!(who(&moving, "app0"), [1, 2, 3, 4]);
}

/// authentik lists a binding of a flow by one of its two ids, and one of an app by the other. The first
/// version of this knew only one of them, and an app whose flow let nobody through was open.
#[test]
fn a_binding_counts_by_either_id_of_what_it_is_bound_to() {
    let by_code = json!({ "policy": id(1) });
    // The app, its flow, and the stage that signs in: each by both.
    for target in [0, APP, CONSENT, CONSENT + 50, 6004, 7004] {
        let mut theirs = behind_flows();
        theirs.bindings = vec![binding(1, target, &by_code)];
        assert!(who(&judged(&theirs), "app0").is_empty(), "{target}");
    }
    // It has one, and no binding says so.
    let mut theirs = behind_flows();
    theirs.flows[1].policies.push(Uuid::from_u128(1));
    assert!(matches!(judge(&theirs, &[]), Err(NotRead::Unreadable(_))));
}

type Change<'a> = Box<dyn Fn(&mut Theirs) + 'a>;

#[test]
fn a_flow_that_can_turn_people_away_closes_the_apps_behind_it() {
    let by_code = json!({ "policy": id(1) });
    let deny = "authentik_stages_deny.denystage";
    let cases: Vec<(&str, Change)> = vec![
        (
            "consent",
            Box::new(|t| {
                t.bindings
                    .push(binding(1, CONSENT, &json!({ "group": id(1) })))
            }),
        ),
        (
            "sign-in",
            Box::new(|t| t.bindings.push(binding(1, SIGN_IN, &by_code))),
        ),
        (
            "consent",
            Box::new(|t| t.stages.push(stage(9, CONSENT, deny))),
        ),
        (
            "sign-in",
            Box::new(|t| t.stages.push(stage(9, SIGN_IN, deny))),
        ),
        // Whom these are not shown to, nobody signs in.
        (
            "sign-in",
            Box::new(|t| t.bindings.push(binding(1, 6004, &by_code))),
        ),
        (
            "sign-in",
            Box::new(|t| t.bindings.push(binding(1, 6001, &by_code))),
        ),
        (
            "sign-in",
            Box::new(|t| t.stages.retain(|one| one.stage != Uuid::from_u128(8004))),
        ),
        (
            "sign-in",
            Box::new(|t| t.validate[0].not_configured_action = "deny".to_owned()),
        ),
        ("sign-in", Box::new(|t| t.validate.clear())),
        (
            "consent",
            Box::new(|t| t.flows[1].authentication = "require_superuser".to_owned()),
        ),
        (
            "sign-in",
            Box::new(|t| t.flows[0].authentication = "require_token".to_owned()),
        ),
        // One that signs people in has nothing to do there either.
        (
            "consent",
            Box::new(|t| {
                t.stages.push(stage(
                    9,
                    CONSENT,
                    "authentik_stages_user_login.userloginstage",
                ))
            }),
        ),
        // A stage that asks for a proof has nothing to do in the app's own flow.
        (
            "consent",
            Box::new(|t| {
                t.stages
                    .push(stage(9, CONSENT, "authentik_stages_password.passwordstage"))
            }),
        ),
        (
            "sign-in",
            Box::new(|t| {
                t.flows[0]
                    .rest
                    .insert("closed_at".to_owned(), serde::de::IgnoredAny);
            }),
        ),
        (
            "consent",
            Box::new(|t| {
                t.stages[4]
                    .rest
                    .insert("only_if".to_owned(), serde::de::IgnoredAny);
            }),
        ),
        // The one that a brand has by itself, when it names none.
        (
            "sign-in",
            Box::new(|t| {
                t.stages.push(stage(9, SIGN_IN, deny));
                t.brands[0].flow_authentication = None;
            }),
        ),
    ];
    for (number, (slug, change)) in cases.into_iter().enumerate() {
        let mut theirs = behind_flows();
        change(&mut theirs);
        let moving = judged(&theirs);
        assert!(who(&moving, "app0").is_empty(), "case {number} is open");
        let flow = Condition::Flow {
            flow: slug.to_owned(),
        };
        assert_eq!(because(&moving, "app0"), [flow], "case {number}");
        assert_eq!(moving.gates.len(), 1, "case {number}");
        assert!(!moving.gates[0].turns_away.is_empty());
        // Said once, and not again at the app.
        assert!(
            !moving
                .left
                .iter()
                .any(|left| matches!(left.why, Why::ForNobody(_)))
        );

        // A yes to this one flow opens it for those it was given to, and is written at it.
        let moving = judge(&theirs, &[slug.to_owned()]).unwrap();
        assert_eq!(who(&moving, "app0"), [1, 2, 3, 4], "case {number}");
        let app = &moving.apps[&TheirApp("app0".to_owned())];
        assert_eq!(app.let_past, [slug]);
        assert!(moving.gates[0].let_past);
    }
}

#[test]
fn a_yes_is_for_one_flow_and_for_nothing_else() {
    let mut theirs = behind_flows();
    theirs.bindings = vec![
        binding(1, SIGN_IN, &json!({ "policy": id(1) })),
        binding(2, CONSENT, &json!({ "policy": id(1) })),
        binding(3, APP + 1, &json!({ "policy": id(1) })),
    ];
    theirs.applications.push(signed_in_to(1));
    let one = judge(&theirs, &["sign-in".to_owned()]).unwrap();
    let flow = Condition::Flow {
        flow: "consent".to_owned(),
    };
    assert_eq!(because(&one, "app0"), [flow]);
    let both = ["sign-in".to_owned(), "consent".to_owned()];
    let both = judge(&theirs, &both).unwrap();
    assert_eq!(who(&both, "app0"), [1, 2, 3, 4]);
    // The app's own policy still stands.
    assert!(who(&both, "app1").is_empty());
    for name in ["*", "all", "Sign-in", ""] {
        let refused = judge(&theirs, &[name.to_owned()]).unwrap_err();
        assert_eq!(refused, NotRead::NoSuchGate(name.to_owned()));
    }
    // Nor one that turns nobody away.
    theirs.bindings.remove(1);
    assert!(judge(&theirs, &["consent".to_owned()]).is_err());
}

#[test]
fn what_is_named_and_not_there_was_changed_meanwhile() {
    let mut cases = vec![with("any", &[json!({ "group": id(77) })])];
    let mut theirs = behind_flows();
    theirs.flows.pop();
    cases.push(theirs);
    let mut theirs = behind_flows();
    theirs.oauth2.clear();
    cases.push(theirs);
    let mut theirs = three_deep();
    theirs.users[0].groups.push(Uuid::from_u128(77));
    cases.push(theirs);
    let mut theirs = three_deep();
    theirs.groups[0].parents.push(Uuid::from_u128(77));
    cases.push(theirs);
    let mut theirs = three_deep();
    theirs.applications = vec![link(0, "any"), link(0, "any")];
    cases.push(theirs);
    for (number, theirs) in cases.iter().enumerate() {
        assert_eq!(
            judge(theirs, &[]).unwrap_err(),
            NotRead::Changed,
            "{number}"
        );
    }
}

#[test]
fn groups_below_each_other_in_a_ring_come_to_an_end() {
    let mut theirs = with("any", &[json!({ "group": id(3) })]);
    theirs.groups[0].parents.push(Uuid::from_u128(3));
    assert_eq!(who(&judged(&theirs), "app0"), [1, 2, 3]);
}

#[test]
fn what_would_take_for_ever_is_refused() {
    // Each of 3,000 apps is open to all of 3,000 people.
    let many = Theirs {
        users: (0..3000).map(|number| user(number, &[])).collect(),
        applications: (0..3000).map(|number| link(number, "any")).collect(),
        ..theirs()
    };
    let refused = Err(NotRead::TooMuch("ways into apps"));
    assert_eq!(judge(&many, &[]).map(|_| ()), refused);
    // A chain of 5,000 groups, and each end of it bound to 1,000 apps.
    let chain = Theirs {
        groups: (1..5000)
            .map(|number| group(number, if number == 1 { &[] } else { &[1] }))
            .collect(),
        applications: (0..1000).map(|number| link(number, "any")).collect(),
        bindings: (0..1000)
            .map(|number| binding(number, APP + number, &json!({ "group": id(1) })))
            .collect(),
        ..theirs()
    };
    assert_eq!(judge(&chain, &[]).map(|_| ()), refused);
}

#[test]
fn a_short_name_that_leads_elsewhere_is_not_read() {
    let too_long = "a".repeat(101);
    for slug in [
        "../../core/users",
        "a/b",
        "",
        "a b",
        "a\u{202e}b",
        "%2e%2e",
        "a?b",
        &too_long,
    ] {
        let mut theirs = with("any", &[]);
        theirs.applications[0].slug = slug.to_owned();
        assert!(
            matches!(judge(&theirs, &[]), Err(NotRead::Unreadable(_))),
            "{slug}"
        );
    }
}

#[test]
fn a_connection_comes_as_far_as_hallkeep_has_it() {
    let mut theirs = behind_flows();
    theirs.oauth2[0].redirect_uris = read(json!([
        { "matching_mode": "strict", "url": "https://a.example.com/in", "redirect_uri_type": "authorization" },
        { "matching_mode": "strict", "url": "https://a.example.com/in", "redirect_uri_type": "authorization" },
        { "matching_mode": "strict", "url": "https://a.example.com/out", "redirect_uri_type": "logout" },
        { "matching_mode": "regex", "url": "https://.*", "redirect_uri_type": "authorization" },
        { "matching_mode": "new", "url": "https://b.example.com/in", "redirect_uri_type": "authorization" },
        { "matching_mode": "strict", "url": "http://c.example.com/in", "redirect_uri_type": "authorization" },
        { "matching_mode": "strict", "url": "https://*.example.com/", "redirect_uri_type": "authorization" },
    ]));
    let app = |moving: &Moving| moving.apps[&TheirApp("app0".to_owned())].clone();
    let moving = judged(&theirs);
    let Connection::Oidc(oidc) = app(&moving).connection else {
        panic!("it is no OIDC");
    };
    assert_eq!(oidc.redirect_addresses, ["https://a.example.com/in"]);
    assert_eq!(oidc.logout_addresses, ["https://a.example.com/out"]);
    assert_eq!(app(&moving).known_by, Some(KnownBy::Hashed));
    let whys: Vec<_> = moving.left.iter().map(|left| &left.why).collect();
    let patterns = ["https://.*", "https://b.example.com/in"]
        .map(str::to_owned)
        .to_vec();
    assert!(whys.contains(&&Why::Pattern(patterns)), "{whys:?}");
    let not_taken = ["http://c.example.com/in", "https://*.example.com/"]
        .map(str::to_owned)
        .to_vec();
    assert!(whys.contains(&&Why::NotTaken(not_taken)), "{whys:?}");

    // A way to know people that is new would make a second account of everybody.
    theirs.oauth2[0].sub_mode = "user_shoe_size".to_owned();
    let moving = judged(&theirs);
    assert_eq!(app(&moving).known_by, None);
    let why = |why: Why| moving.left.iter().any(|left| left.why == why);
    assert!(why(Why::KnownBy("user_shoe_size".to_owned())));
}

#[test]
fn a_front_check_is_for_one_host() {
    let proxy = |mode: &str, paths: &str| {
        let mut theirs = behind_flows();
        theirs.applications[0].provider_obj =
            read(provider("authentik_providers_proxy.proxyprovider"));
        theirs.proxies = vec![read(json!({
            "pk": 1, "mode": mode, "external_host": "https://Rota.example.com/", "skip_path_regex": paths,
            "basic_auth_enabled": false, "outpost_set": ["Outpost"],
        }))];
        let moving = judged(&theirs);
        let connection = moving.apps[&TheirApp("app0".to_owned())].connection.clone();
        let host = match connection {
            Connection::FrontCheck { host } => Some(host),
            _ => None,
        };
        let whys = moving
            .left
            .into_iter()
            .filter(|left| left.about != About::Installation);
        (host, whys.map(|left| left.why).collect::<Vec<_>>())
    };
    let host = Some("rota.example.com".to_owned());
    let (found, whys) = proxy("forward_single", "");
    assert_eq!(found, host);
    assert!(!whys.contains(&Why::OwnProxy) && !whys.contains(&Why::OpenPaths));
    let (found, whys) = proxy("proxy", "^/api");
    assert_eq!(found, host);
    assert!(whys.contains(&Why::OwnProxy) && whys.contains(&Why::OpenPaths));
    let (found, whys) = proxy("forward_domain", "");
    assert_eq!(found, None);
    assert!(whys.contains(&Why::WholeDomain));
}

/// Who can open an app by authentik's documentation, written down apart from the code above and from the
/// other end: for one person, each binding is asked, and what is not known here says nothing (None).
fn by_the_book(theirs: &Theirs, person: i64) -> Option<bool> {
    let user = theirs.users.iter().find(|user| user.pk == person).unwrap();
    let is_in = |group: Uuid| {
        let mut own = user.groups.clone();
        for _ in 0..theirs.groups.len() {
            for one in own.clone() {
                let one = theirs.groups.iter().find(|group| group.pk == one).unwrap();
                own.extend(&one.parents);
            }
            own.sort();
            own.dedup();
        }
        own.contains(&group)
    };
    let counts = theirs
        .bindings
        .iter()
        .filter(|one| one.enabled && !one.dry_run);
    let answers = counts.map(|one| {
        let answer = match (one.group, one.user, one.policy) {
            (Some(group), _, _) => is_in(group),
            (_, Some(user), _) => user == person,
            _ => return None,
        };
        Some(answer != one.negate)
    });
    let answers: Vec<_> = answers.collect();
    if answers.is_empty() {
        return Some(theirs.settings.flags.core_default_app_access);
    }
    let any = theirs.applications[0].policy_engine_mode == "any";
    if answers.contains(&Some(any)) {
        return Some(any);
    }
    if answers.contains(&None) {
        None
    } else {
        Some(!any)
    }
}

fn some_authentik() -> impl Strategy<Value = Theirs> {
    let bound = (0..3_u8, 0..5_u8, any::<bool>(), 0..8_u8, 0..8_u8).prop_map(
        |(kind, which, negate, off, dry)| {
            let mut what = json!({ "negate": negate, "enabled": off != 0, "dry_run": dry == 0 });
            match kind {
                0 if which == 0 => what["policy"] = id(1),
                1 => what["user"] = json!(i64::from(which) + 1),
                _ => what["group"] = id(u128::from(which) + 1),
            }
            what
        },
    );
    let groups = proptest::collection::vec(proptest::collection::btree_set(1..6_u128, 0..3), 5);
    let people = proptest::collection::vec(
        (proptest::collection::btree_set(1..6_u128, 0..3), 0..6_u8),
        5,
    );
    let mode = prop_oneof![Just("any"), Just("all")];
    let bound = proptest::collection::vec(bound, 0..4);
    let all = (groups, people, mode, bound, any::<bool>());
    all.prop_map(|(groups, people, mode, bound, open)| {
        let mut theirs = with(mode, &bound);
        theirs.settings.flags.core_default_app_access = open;
        // Rings too, which authentik does not make.
        theirs.groups = (1..)
            .zip(groups)
            .map(|(number, above)| group(number, &Vec::from_iter(above)))
            .collect();
        theirs.users = (1..)
            .zip(people)
            .map(|(number, (groups, disabled))| {
                let mut user = user(number, &Vec::from_iter(groups));
                user.is_active = disabled != 0;
                user
            })
            .collect();
        theirs
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4000))]

    /// Nobody gets into something they could not open before, and whoever loses it is told why.
    #[test]
    fn nobody_gets_in_who_could_not(theirs in some_authentik()) {
        let moving = judged(&theirs);
        let app = &moving.apps[&TheirApp("app0".to_owned())];
        let ours = app.access.who(&moving.groups);
        let closed = matches!(app.access, Access::Nobody { .. });
        for user in &theirs.users {
            let could = by_the_book(&theirs, user.pk);
            let can = ours.contains(&TheirPerson(user.pk));
            if can {
                prop_assert_eq!(could, Some(true));
                prop_assert!(user.is_active);
            } else if user.is_active && !closed {
                prop_assert_eq!(could, Some(false));
            }
        }
        // It is closed for a policy that counts, when nothing counts and the setting says so, and for
        // nothing else.
        let mut in_force = theirs.bindings.iter().filter(|one| one.in_force()).peekable();
        let kept_closed = in_force.peek().is_none() && !theirs.settings.flags.core_default_app_access;
        prop_assert_eq!(closed, kept_closed || in_force.any(|one| one.policy.is_some()));
        // Whoever surely could, could.
        if let Access::Nobody { surely, .. } = &app.access {
            for person in Access::To(surely.clone()).who(&moving.groups) {
                prop_assert_eq!(by_the_book(&theirs, person.0), Some(true));
            }
        }
        // Held against what authentik says itself, only what was announced differs.
        let says = moving.people.keys().filter(|one| by_the_book(&theirs, one.0) != Some(false));
        let opens = BTreeMap::from([(TheirApp("app0".to_owned()), says.copied().collect())]);
        for one in moving.against(&crate::Said { opens }) {
            prop_assert_eq!(one.is, Differs::Announced);
        }
    }
}

/// What stands in the report, but for what is so in all of these tests: groups below another, apps that are
/// open to all, and the two flows, which are home-made.
fn whys(moving: &Moving) -> Vec<Why> {
    let left = moving
        .left
        .iter()
        .filter(|left| !matches!(left.why, Why::Below(_)));
    left.map(|left| left.why.clone())
        .filter(|why| !matches!(why, Why::Frozen(_) | Why::Flow | Why::NewName { .. }))
        .collect()
}

#[test]
fn what_an_app_is_told_by_code_is_named() {
    let mapping = |number: u128, name: &str, managed: Option<&str>| {
        read(json!({ "pk": id(number), "name": name, "managed": managed }))
    };
    let mut theirs = behind_flows();
    theirs.mappings = vec![
        mapping(
            1,
            "OpenID",
            Some("goauthentik.io/providers/oauth2/scope-openid"),
        ),
        mapping(
            2,
            "Lasting",
            Some("goauthentik.io/providers/oauth2/scope-offline_access"),
        ),
        mapping(3, "Shoe size", None),
        mapping(4, "From a blueprint", Some("example.com/hats")),
    ];
    let offline = |moving: &Moving| match &moving.apps[&TheirApp("app0".to_owned())].connection {
        Connection::Oidc(oidc) => oidc.offline_access,
        _ => panic!("it is no OIDC"),
    };
    let maps = |theirs: &mut Theirs, numbers: &[u128]| {
        let numbers = numbers.iter().map(|number| Uuid::from_u128(*number));
        theirs.applications[0]
            .provider_obj
            .as_mut()
            .unwrap()
            .property_mappings = numbers.collect();
    };
    maps(&mut theirs, &[1]);
    assert_eq!(
        (offline(&judged(&theirs)), whys(&judged(&theirs))),
        (false, vec![])
    );
    maps(&mut theirs, &[1, 2, 3, 4]);
    let moving = judged(&theirs);
    assert!(offline(&moving));
    let more = |name: &str| Why::ToldMore(name.to_owned());
    assert_eq!(whys(&moving), [more("Shoe size"), more("From a blueprint")]);
}

#[test]
fn a_saml_app_comes_with_its_addresses_and_is_named() {
    let mut theirs = behind_flows();
    theirs.applications[0].provider_obj = read(provider("authentik_providers_saml.samlprovider"));
    for (audience, app_id) in [("https://ledger.example.com", true), ("", false)] {
        theirs.saml = vec![read(json!({
            "pk": 1, "acs_url": "https://ledger.example.com/saml", "audience": audience,
            "signing_kp": null, "verification_kp": null, "encryption_kp": null,
        }))];
        let moving = judged(&theirs);
        let Connection::Saml(saml) = &moving.apps[&TheirApp("app0".to_owned())].connection else {
            panic!("it is no SAML");
        };
        assert_eq!(saml.answer_at, "https://ledger.example.com/saml");
        assert_eq!(saml.app_id.is_some(), app_id);
        assert_eq!(whys(&moving), [Why::Saml]);
    }
}

#[test]
fn the_rest_of_an_app_is_kept_or_named() {
    let mut theirs = behind_flows();
    let app = |moving: &Moving| moving.apps[&TheirApp("app0".to_owned())].clone();
    let told_at = |app: App| match app.connection {
        Connection::Oidc(oidc) => oidc.tell_sign_out_address,
        _ => panic!("it is no OIDC"),
    };
    theirs.applications[0].meta_launch_url = "https://app.example.com/".to_owned();
    theirs.oauth2[0].logout_uri = Some("https://app.example.com/told".to_owned());
    let moving = judged(&theirs);
    assert_eq!(
        app(&moving).launch_address.as_deref(),
        Some("https://app.example.com/")
    );
    assert_eq!(
        told_at(app(&moving)).as_deref(),
        Some("https://app.example.com/told")
    );
    assert_eq!(whys(&moving), []);
    theirs.oauth2[0].logout_method = "frontchannel".to_owned();
    let moving = judged(&theirs);
    assert_eq!(told_at(app(&moving)), None);
    assert_eq!(whys(&moving), [Why::ToldInBrowser]);
    theirs.oauth2[0].logout_uri = None;

    for odd in ["https://app.example.com/%(username)s", "blank://blank"] {
        theirs.applications[0].meta_launch_url = odd.to_owned();
        let moving = judged(&theirs);
        assert_eq!(app(&moving).launch_address, None);
        assert_eq!(whys(&moving), [Why::NotTaken(vec![odd.to_owned()])]);
    }
    theirs.applications[0].meta_launch_url = String::new();

    let mut address = |count: usize| {
        let all = (0..count).map(|number| json!({
            "matching_mode": "strict", "url": format!("https://a.example.com/{number}"), "redirect_uri_type": "authorization",
        }));
        theirs.oauth2[0].redirect_uris = read(all.collect());
        whys(&judged(&theirs))
    };
    assert_eq!(address(values::MOST_ADDRESSES), []);
    assert_eq!(
        address(values::MOST_ADDRESSES + 1),
        [Why::NotTaken(vec!["https://a.example.com/50".to_owned()])]
    );
    let closed = Why::ForNobody(Condition::NoRedirect);
    assert_eq!(address(0), [closed, Why::NoWayBack]);
    // It has no secret, and needs none.
    let mut theirs = behind_flows();
    theirs.oauth2[0].client_type = "public".to_owned();
    assert_eq!(whys(&judged(&theirs)), []);
    theirs.entitlements = vec![
        read(json!({ "pbm_uuid": id(1), "name": "Editors", "app": id(0) })),
        read(json!({ "pbm_uuid": id(2), "name": "Of another", "app": id(1) })),
    ];
    assert_eq!(
        whys(&judged(&theirs)),
        [Why::Entitlements(vec!["Editors".to_owned()])]
    );
}

#[test]
fn an_app_gets_the_ids_as_they_are_there() {
    let mut theirs = three_deep();
    for (number, upn) in [json!("robin"), json!(17), json!(["robin"])]
        .into_iter()
        .enumerate()
    {
        theirs.users[number].attributes.upn = Some(upn);
    }
    let moving = judged(&theirs);
    let upn = |number| moving.people[&TheirPerson(number)].known_as.upn.as_deref();
    assert_eq!(
        [upn(1), upn(2), upn(3), upn(4)],
        [Some("robin"), Some("17"), None, None]
    );
}

#[test]
fn what_belongs_to_no_app_is_named_once_and_what_everybody_has_is_not() {
    let source = |number: u128, name: &str, enabled: bool, managed: Option<&str>| {
        read(json!({ "pk": id(number), "name": name, "enabled": enabled, "managed": managed }))
    };
    let mut theirs = behind_flows();
    theirs.flows.extend([
        flow(910, "default-recovery", "recovery", "none"),
        flow(911, "initial-setup", "stage_configuration", "none"),
        flow(912, "welcome", "enrollment", "none"),
        // It turns people away, and no app is behind it.
        flow(913, "for-admins", "authorization", "require_superuser"),
    ]);
    theirs.sources = vec![
        source(1, "Built in", true, Some("goauthentik.io/sources/inbuilt")),
        source(2, "Example login", true, None),
        source(3, "Off", false, None),
    ];
    theirs.outposts = vec![read(json!({ "pk": id(1), "name": "Outpost" }))];
    let moving = judged(&theirs);
    let named: Vec<_> = moving
        .left
        .iter()
        .filter(|left| left.about == About::Installation)
        .map(|left| (left.called.as_str(), left.why.clone()))
        .collect();
    let expected = [
        ("sign-in", Why::Flow),
        ("consent", Why::Flow),
        ("welcome", Why::Flow),
        ("for-admins", Why::Flow),
        ("default-*", Why::OwnFlows),
        ("Example login", Why::Source),
        ("Outpost", Why::Outpost),
    ];
    assert_eq!(named, expected);
    assert_eq!(moving.gates, []);
}

/// Whoever says yes has to know to what.
#[test]
fn a_gate_says_what_turns_whom_away() {
    let deny = "authentik_stages_deny.denystage";
    let mut theirs = behind_flows();
    theirs
        .stages
        .extend([stage(8, SIGN_IN, deny), stage(9, SIGN_IN, deny)]);
    theirs.validate[0].not_configured_action = "deny".to_owned();
    theirs.bindings = vec![
        binding(1, SIGN_IN, &json!({ "policy": id(1) })),
        binding(2, SIGN_IN, &json!({ "group": id(1), "negate": true })),
        binding(3, SIGN_IN, &json!({ "user": 2 })),
        binding(4, 6009, &json!({ "group": id(3) })),
        binding(5, 6009, &json!({ "policy": id(1) })),
    ];
    let moving = judged(&theirs);
    let said: Vec<_> = moving.gates[0]
        .turns_away
        .iter()
        .map(ToString::to_string)
        .collect();
    let expected = [
        "It asks for the policy \"By code\".",
        "It asks for not the group \"Group 1\".",
        "It asks for the person \"person2\".",
        "Its stage \"Stage 3\" turns away whoever has no second step.",
        "Its stage \"Stage 8\" (Kind) can stop everybody.",
        "Its stage \"Stage 9\" (Kind) depends on the group \"Group 3\" and the policy \"By code\".",
    ];
    assert_eq!(said, expected);
}

/// A setting for the whole installation closes every app that nothing counts for.
#[test]
fn an_app_that_nothing_is_bound_to_is_closed_where_a_setting_says_so() {
    let off = json!({ "group": id(1), "enabled": false });
    let dry = json!({ "group": id(1), "dry_run": true });
    for bound in [vec![], vec![off], vec![dry]] {
        let mut theirs = with("any", &bound);
        assert_eq!(who(&judged(&theirs), "app0"), [1, 2, 3, 4]);
        theirs.settings.flags.core_default_app_access = false;
        let moving = judged(&theirs);
        assert!(who(&moving, "app0").is_empty(), "{bound:?}");
        assert_eq!(because(&moving, "app0"), [Condition::NotGiven]);
        assert!(whys(&moving).contains(&Why::ForNobody(Condition::NotGiven)));
        // It says nothing about an app that is given to somebody.
        theirs.bindings.push(binding(9, APP, &json!({ "user": 1 })));
        assert_eq!(who(&judged(&theirs), "app0"), [1]);
    }
}

/// authentik takes the first sign-in flow by itself when no brand is there for an address.
#[test]
fn without_a_brand_the_sign_in_flow_counts_all_the_same() {
    let closed = |brands: Vec<Value>| {
        let mut theirs = behind_flows();
        theirs
            .flows
            .push(flow(902, "other", "authentication", "none"));
        theirs.bindings = vec![binding(1, SIGN_IN, &json!({ "policy": id(1) }))];
        theirs.brands = brands.into_iter().map(read).collect();
        let moving = judged(&theirs);
        assert!(who(&moving, "app0").is_empty(), "{:?}", theirs.brands);
        because(&moving, "app0").len()
    };
    let brand = |default, flow: Value| json!({ "brand_uuid": id(1), "default": default, "flow_authentication": flow, "attributes": {} });
    // The one that is named, and none beside it.
    assert_eq!(closed(vec![brand(true, id(SIGN_IN))]), 1);
    // The other signs nobody in, so it is named too wherever it can be the one.
    assert_eq!(closed(vec![]), 2);
    assert_eq!(closed(vec![brand(true, json!(null))]), 2);
    // For every address but its own there is none.
    assert_eq!(closed(vec![brand(false, id(902))]), 2);
}

#[test]
fn every_group_that_gets_another_name_is_named() {
    let mut theirs = three_deep();
    theirs.groups = (1..)
        .zip([
            "Admins!", "Admins", "admins", "On call", "ADMINS", "admins-2",
        ])
        .map(|(number, name)| crate::theirs::Group {
            name: name.to_owned(),
            ..group(number, &[])
        })
        .collect();
    let renamed = |moving: &Moving| -> Vec<_> {
        let left = moving.left.iter().filter_map(|left| match &left.why {
            Why::NewName { here, taken_by, .. } => {
                Some((left.called.clone(), here.clone(), taken_by.clone()))
            }
            _ => None,
        });
        left.map(|(there, here, by)| format!("{there} {here} {}", by.unwrap_or_default()))
            .collect()
    };
    let moving = judged(&theirs);
    assert_eq!(
        renamed(&moving),
        [
            "Admins! admins-5 admins",
            "Admins admins-3 admins",
            "On call on-call ",
            "ADMINS admins-4 admins",
        ]
    );
    // Without one that is called that already, the nearest has it.
    theirs.users.clear();
    theirs.groups.remove(2);
    assert_eq!(renamed(&judged(&theirs))[1], "Admins admins ");
}

#[test]
fn whoever_runs_authentik_is_named() {
    let mut theirs = three_deep();
    theirs.groups[0].is_superuser = true;
    let superusers = |moving: Moving| {
        moving
            .left
            .into_iter()
            .filter(|left| left.why == Why::Superusers)
            .map(|left| left.called)
            .collect::<Vec<_>>()
    };
    assert_eq!(superusers(judged(&theirs)), ["Group 1"]);
}

/// authentik's own answer is yes for each of these, and its sign-in page lets nobody through.
#[test]
fn an_app_that_nobody_can_sign_in_to_there_is_for_nobody() {
    let device = "urn:ietf:params:oauth:grant-type:device_code";
    let no_grant =
        |some: &[&str]| Condition::NoGrant(some.iter().map(|one| (*one).to_owned()).collect());
    let cases = [
        (vec![], no_grant(&[])),
        (
            vec!["client_credentials"],
            no_grant(&["client_credentials"]),
        ),
        (
            vec!["refresh_token", "password"],
            no_grant(&["refresh_token", "password"]),
        ),
        (vec![device, "refresh_token"], Condition::DeviceCode),
    ];
    let mut theirs = behind_flows();
    let with = |theirs: &mut Theirs, grants: Vec<&str>| {
        theirs.oauth2[0].grant_types = grants.into_iter().map(str::to_owned).collect();
    };
    for (grants, condition) in cases {
        // Also for whoever it was given to by name, who is not said to be sure of it.
        for bound in [vec![], vec![binding(1, APP, &json!({ "user": 1 }))]] {
            with(&mut theirs, grants.clone());
            theirs.bindings = bound;
            let moving = judged(&theirs);
            let access = Access::Nobody {
                because: vec![condition.clone()],
                surely: BTreeSet::new(),
            };
            assert_eq!(moving.apps[&TheirApp("app0".to_owned())].access, access);
            assert!(whys(&moving).contains(&Why::ForNobody(condition.clone())));
        }
    }
    theirs.bindings.clear();
    for grant in ["authorization_code", "implicit", "hybrid"] {
        with(&mut theirs, vec!["client_credentials", grant]);
        let moving = judged(&theirs);
        assert_eq!(who(&moving, "app0"), [1, 2, 3, 4], "{grant}");
        let in_browser = whys(&moving).contains(&Why::TokensInBrowser);
        assert_eq!(in_browser, grant != "authorization_code");
    }
    // One that can do both needs nothing.
    with(&mut theirs, vec!["authorization_code", "implicit"]);
    assert!(!whys(&judged(&theirs)).contains(&Why::TokensInBrowser));
    // An address to go to after signing out is no way in.
    theirs.oauth2[0].redirect_uris[0].redirect_uri_type = "logout".to_owned();
    assert_eq!(because(&judged(&theirs), "app0"), [Condition::NoRedirect]);
}

#[test]
fn an_app_without_a_flow_is_for_nobody() {
    let mut theirs = behind_flows();
    let provider = |theirs: &mut Theirs, change: fn(&mut crate::theirs::Provider)| {
        change(theirs.applications[0].provider_obj.as_mut().unwrap());
    };
    provider(&mut theirs, |one| one.authorization_flow = None);
    assert_eq!(because(&judged(&theirs), "app0"), [Condition::NoFlow]);
    // Nothing signs anybody in, and no brand says what would.
    let mut theirs = behind_flows();
    theirs.brands.clear();
    theirs
        .flows
        .retain(|flow| flow.designation != "authentication");
    assert_eq!(because(&judged(&theirs), "app0"), [Condition::NoFlow]);
}

/// An app can have a flow of its own to sign in with, which counts instead of the brand's.
#[test]
fn an_apps_own_sign_in_flow_closes_it() {
    let mut theirs = behind_flows();
    theirs
        .flows
        .push(flow(902, "own", "authentication", "none"));
    let steps = [
        "identification.identificationstage",
        "user_login.userloginstage",
    ];
    let steps = (20..)
        .zip(steps)
        .map(|(number, kind)| stage(number, 902, &format!("authentik_stages_{kind}")));
    theirs.stages.extend(steps);
    theirs.applications[0]
        .provider_obj
        .as_mut()
        .unwrap()
        .authentication_flow = Some(Uuid::from_u128(902));
    assert_eq!(who(&judged(&theirs), "app0"), [1, 2, 3, 4]);
    let by = |target| vec![binding(1, target, &json!({ "group": id(1) }))];
    // The brand's flow is not asked, so what closes it closes nothing here.
    theirs.bindings = by(SIGN_IN);
    assert_eq!(who(&judged(&theirs), "app0"), [1, 2, 3, 4]);
    for target in [902, 6021] {
        theirs.bindings = by(target);
        let flow = "own".to_owned();
        assert_eq!(
            because(&judged(&theirs), "app0"),
            [Condition::Flow { flow }]
        );
    }
}

#[test]
fn a_front_check_needs_an_outpost_there() {
    let mut theirs = behind_flows();
    theirs.applications[0].provider_obj = read(provider("authentik_providers_proxy.proxyprovider"));
    let proxy = |outposts: Value| {
        vec![read(json!({
            "pk": 1, "mode": "forward_single", "external_host": "https://rota.example.com", "skip_path_regex": "",
            "basic_auth_enabled": true, "outpost_set": outposts,
        }))]
    };
    theirs.proxies = proxy(json!(["Outpost"]));
    let moving = judged(&theirs);
    assert_eq!(who(&moving, "app0"), [1, 2, 3, 4]);
    assert!(matches!(whys(&moving)[..], [Why::Settings(_)]));
    theirs.proxies = proxy(json!([]));
    assert_eq!(because(&judged(&theirs), "app0"), [Condition::NoOutpost]);
}

#[test]
fn what_a_connection_has_and_hallkeep_has_not_is_named_when_it_is_on() {
    let settings = |theirs: &Theirs| {
        let whys = whys(&judged(theirs)).into_iter();
        whys.filter_map(|why| match why {
            Why::Settings(all) => Some(all.join("; ")),
            _ => None,
        })
        .collect::<Vec<_>>()
    };
    let mut theirs = behind_flows();
    assert!(settings(&theirs).is_empty());
    theirs.oauth2[0].signing_key = None;
    assert_eq!(
        settings(&theirs),
        ["the signature of its ID token with its secret (HS256)"]
    );
    let one = &mut theirs.oauth2[0];
    one.encryption_key = Some(Uuid::from_u128(1));
    one.issuer_mode = "global".to_owned();
    one.jwt_federation_providers = vec![serde::de::IgnoredAny];
    let all = settings(&theirs);
    assert_eq!(all[0].split("; ").count(), 4, "{all:?}");
    theirs.oauth2[0].jwt_federation_providers.clear();
    theirs.oauth2[0].jwt_federation_sources = vec![serde::de::IgnoredAny];
    assert_eq!(settings(&theirs), all);

    theirs.applications[0].provider_obj = read(provider("authentik_providers_saml.samlprovider"));
    let saml = |key: Value| {
        vec![read(json!({
            "pk": 1, "acs_url": "https://ledger.example.com/saml", "audience": "",
            "signing_kp": key, "verification_kp": key, "encryption_kp": key,
        }))]
    };
    theirs.saml = saml(json!(null));
    assert!(settings(&theirs).is_empty());
    theirs.saml = saml(id(1));
    assert_eq!(settings(&theirs)[0].split("; ").count(), 3);
}

#[test]
fn a_second_step_that_everybody_has_to_have_is_named() {
    let mut theirs = behind_flows();
    let named = |theirs: &Theirs| {
        let left = judged(theirs).left.into_iter();
        left.filter(|left| left.why == Why::SecondStep)
            .map(|left| left.called)
            .collect::<Vec<_>>()
    };
    assert!(named(&theirs).is_empty());
    theirs.validate[0].not_configured_action = "configure".to_owned();
    assert_eq!(named(&theirs), ["sign-in"]);
    assert_eq!(who(&judged(&theirs), "app0"), [1, 2, 3, 4]);
    // No app is behind it.
    theirs.applications.clear();
    assert!(named(&theirs).is_empty());
}

/// Then nobody but they themselves says that an address there is theirs.
#[test]
fn whoever_can_write_another_address_there_is_known() {
    let can = |theirs: &Theirs| {
        let people = judged(theirs).people;
        let can = people.into_iter().filter(|(_, one)| one.changes_address);
        can.map(|(id, _)| id.0).collect::<Vec<_>>()
    };
    let yes = |yes: Value| read(json!({ "goauthentik.io/user/can-change-email": yes }));
    // 1 is in the lowest group, 2 in the one above, 3 in none.
    let mut theirs = three_deep();
    theirs.users = vec![user(1, &[3]), user(2, &[2]), user(3, &[])];
    assert_eq!(can(&theirs), [0; 0]);
    theirs.groups[1].attributes = yes(json!(true));
    assert_eq!(can(&theirs), [1, 2]);
    // Which of two groups counts, their names decide there.
    theirs.groups[2].attributes = yes(json!(false));
    assert_eq!(can(&theirs), [1, 2]);
    // Somebody's own counts before that.
    theirs.users[0].attributes = yes(json!(false));
    theirs.users[2].attributes = yes(json!("yes"));
    assert_eq!(can(&theirs), [2, 3]);

    let mut theirs = three_deep();
    theirs.users = vec![user(1, &[3]), user(2, &[])];
    theirs.groups[2].attributes = yes(json!(false));
    for of_all in [true, false] {
        theirs.settings.default_user_change_email = of_all;
        theirs.brands[0].attributes = yes(json!(!of_all));
        assert_eq!(can(&theirs), [2]);
    }
}

/// An app may know them by it, and then they could be somebody else to it.
#[test]
fn whoever_can_write_another_login_there_is_known_apart_from_that() {
    let can = |theirs: &Theirs| {
        let people = judged(theirs).people.into_iter();
        let can = people.map(|(id, one)| {
            assert!(!one.changes_address);
            (id.0, one.changes_login, one.changes_name)
        });
        can.collect::<Vec<_>>()
    };
    let mut theirs = three_deep();
    theirs.users = vec![user(1, &[3]), user(2, &[])];
    assert_eq!(can(&theirs), [(1, false, false), (2, false, false)]);
    let yes = json!({ "goauthentik.io/user/can-change-username": true });
    theirs.groups[2].attributes = read(yes);
    assert_eq!(can(&theirs), [(1, true, false), (2, false, false)]);
    theirs.settings.default_user_change_username = true;
    assert_eq!(can(&theirs), [(1, true, false), (2, true, false)]);
    theirs.settings.default_user_change_name = true;
    let no = json!({ "goauthentik.io/user/can-change-name": false });
    theirs.groups[2].attributes = read(no);
    assert_eq!(can(&theirs), [(1, true, false), (2, true, true)]);
}

/// Whoever left and came back has a new number there, and mostly the address of before.
#[test]
fn the_address_of_whoever_is_disabled_is_kept_unless_another_has_it() {
    let mut theirs = three_deep();
    theirs.users = (1..4).map(|number| user(number, &[])).collect();
    theirs.users[0].is_active = false;
    theirs.users[1].is_active = false;
    theirs.users[1].email = "PERSON3@example.com".to_owned();
    let disabled = judged(&theirs).disabled;
    let kept = (TheirPerson(1), "person1@example.com".to_owned());
    assert_eq!(disabled, BTreeMap::from([kept]));
}

/// None is called exactly that, so nobody can say which of them an app means that is told `admins`.
#[test]
fn groups_that_would_have_one_name_stop_the_move() {
    let mut theirs = three_deep();
    for (group, name) in theirs.groups.iter_mut().zip(["Admins", "ADMINS", "Staff"]) {
        group.name = name.to_owned();
    }
    let moving = judged(&theirs);
    let stops: Vec<_> = moving.stopped_by().collect();
    assert_eq!(stops.len(), 1);
    assert_eq!(stops[0].called, "admins");
    assert_eq!(
        stops[0].why,
        Why::SameName(vec!["Admins".to_owned(), "ADMINS".to_owned()])
    );
    let no_file = moving
        .files("northwind", &crate::Said::default(), moving.reached())
        .unwrap_err();
    assert_eq!(no_file, crate::NoFile::SameName(vec!["admins".to_owned()]));
    // One that has it keeps it, and the other has a number: that is said and stops nothing.
    theirs.groups[1].name = "admins".to_owned();
    assert_eq!(judged(&theirs).stopped_by().count(), 0);
}

/// Null says something. A field that is not there says nothing, and must not be taken for null.
#[test]
fn a_field_that_is_missing_stops_the_reading() {
    fn needs<T: serde::de::DeserializeOwned>(whole: &Value, fields: &[&str]) {
        assert!(serde_json::from_value::<T>(whole.clone()).is_ok());
        for field in fields {
            let mut without = whole.clone();
            assert!(
                without.as_object_mut().unwrap().remove(*field).is_some(),
                "{field}"
            );
            assert!(serde_json::from_value::<T>(without).is_err(), "{field}");
        }
    }
    let whole = provider("authentik_providers_oauth2.oauth2provider");
    needs::<crate::theirs::Provider>(&whole, &["authentication_flow", "authorization_flow"]);
    let whole = json!({ "brand_uuid": id(1), "default": true, "flow_authentication": null, "attributes": {} });
    needs::<crate::theirs::Brand>(&whole, &["default", "flow_authentication", "attributes"]);
    let whole = json!({
        "pk": 1, "client_type": "public", "client_id": "", "redirect_uris": [],
        "sub_mode": "", "logout_uri": "", "logout_method": "", "include_claims_in_id_token": true,
        "grant_types": [], "signing_key": null, "encryption_key": null, "issuer_mode": "",
        "jwt_federation_sources": [], "jwt_federation_providers": [],
    });
    needs::<OAuth2>(
        &whole,
        &[
            "grant_types",
            "redirect_uris",
            "signing_key",
            "encryption_key",
        ],
    );
    let whole = json!({
        "pk": id(1), "target": id(1), "policy": null, "group": null, "user": null, "negate": false,
        "enabled": true, "expiring": false, "expires": null,
    });
    needs::<Binding>(&whole, &["negate", "enabled", "expiring", "expires"]);
}
