//! Joining a customer of an app by the domain of one's address (ticket 42g, refusal R73).

use hallkeep_core::{
    ByDomain, Departures, Invitations, JoinsByDomain, Keeps, MaySignUp, MembershipId,
    NewInvitation, NewLink, Opens, Role, WhoSignsUp,
};

use super::who::{WAIT, only};
use super::*;
use crate::customers::tests::{customer, full, known, shown, signs, stranger};

const AT: &str = "lakeside.example";
const ROBIN_AT: &str = "robin@lakeside.example";

impl Open {
    /// Another customer of the app, which has proven the domain and lets people there join.
    async fn lets_in(&self, link: u8) -> OrganizationId {
        let (store, a) = (&self.fixture.store, &self.fixture.a);
        let new = customer(a.app, link);
        let by = operator(a.organization);
        store.make_customer(&by, &new, None, now()).await.unwrap();
        self.proves(new.id).await;
        new.id
    }

    async fn proves(&self, organization: OrganizationId) {
        self.run(&format!(
            "INSERT INTO domains (organization_id, domain, value, added_at, seen_at, joins)
            VALUES ('{}', '{AT}', 'v', now(), now(), true)",
            organization.as_uuid()
        ))
        .await;
    }

    async fn comes_by_domain(&self, to: OrganizationId, address: &str) -> SignedUp {
        let (store, app) = (&self.fixture.store, self.fixture.a.app);
        stranger(store, app, &SignsUpTo::ByDomain(to), address).await
    }

    /// Where the page would offer somebody new with this address to go.
    async fn offered(&self, address: &str) -> Vec<OrganizationId> {
        let (store, app) = (&self.fixture.store, self.fixture.a.app);
        let code = shown(store, app, address).await;
        match store
            .may_sign_up(code, WantsInto::Unsaid, now())
            .await
            .unwrap()
        {
            MaySignUp::Yes { by_domain, .. } => {
                by_domain.into_iter().map(|one| one.organization).collect()
            }
            _ => Vec::new(),
        }
    }

    async fn members_at(&self, address: &str) -> String {
        self.value(&format!(
            "SELECT count(*)::text FROM memberships WHERE address = '{address}' AND ended_at IS NULL"
        ))
        .await
    }
}

async fn open() -> Open {
    let open = Open::create().await;
    open.run("DELETE FROM domains").await;
    open
}

#[tokio::test]
async fn somebody_new_at_a_proven_domain_comes_in_at_once_where_others_wait() {
    let open = open().await;
    open.set(&WAIT).await;
    let lakeside = open.lets_in(5).await;
    assert_eq!(open.offered(ROBIN_AT).await, [lakeside]);
    assert_eq!(open.offered("robin@example.com").await, []);

    let came = open.comes_by_domain(lakeside, ROBIN_AT).await;
    assert_eq!(came, SignedUp::Joined(lakeside));
    // Nobody is asked, and the app is theirs.
    assert_eq!(open.strangers().await, "");
    let given = format!(
        "SELECT count(*)::text FROM access WHERE organization_id = '{}' AND app_id = '{{app}}'
            AND membership_id = (SELECT id FROM memberships WHERE address = '{ROBIN_AT}')",
        lakeside.as_uuid()
    );
    assert_eq!(open.value(&given).await, "1");
    let said = "SELECT details ->> 'domain' FROM audit_log WHERE kind = 'signed_up'";
    assert_eq!(open.value(said).await, AT);
}

#[tokio::test]
async fn nobody_comes_in_by_a_domain_that_does_not_let_them_in_now() {
    let open = open().await;
    let lakeside = open.lets_in(5).await;
    for undo in [
        "UPDATE domains SET joins = false",
        "UPDATE domains SET seen_at = now() - interval '73 hours'",
        "UPDATE domains SET seen_at = NULL",
        "UPDATE domains SET domain = 'other.example'",
    ] {
        open.run(undo).await;
        assert_eq!(open.offered(ROBIN_AT).await, [], "{undo}");
        let came = open.comes_by_domain(lakeside, ROBIN_AT).await;
        assert_eq!(came, SignedUp::NotOpen, "{undo}");
        let back = format!("UPDATE domains SET joins = true, seen_at = now(), domain = '{AT}'");
        open.run(&back).await;
    }
    // A domain is meant exactly.
    for other in ["robin@mail.lakeside.example", "robin@notlakeside.example"] {
        let came = open.comes_by_domain(lakeside, other).await;
        assert_eq!(came, SignedUp::NotOpen, "{other}");
    }
    assert_eq!(open.members_at(ROBIN_AT).await, "0");
    // It was as it is now all along.
    let came = open.comes_by_domain(lakeside, ROBIN_AT).await;
    assert_eq!(came, SignedUp::Joined(lakeside));
}

#[tokio::test]
async fn a_domain_counts_for_the_customers_of_one_app_and_only_while_it_takes_people() {
    let open = open().await;
    let lakeside = open.lets_in(5).await;
    // An organization that is no customer of this app, with the same domain, proven.
    let other = open.fixture.b.organization;
    open.proves(other).await;
    assert_eq!(open.offered(ROBIN_AT).await, [lakeside]);
    let came = open.comes_by_domain(other, ROBIN_AT).await;
    assert_eq!(came, SignedUp::NotOpen);

    for off in [
        "UPDATE sign_ups SET on_since = NULL",
        "UPDATE apps SET disabled_at = now() WHERE id = '{app}'",
    ] {
        open.run(off).await;
        let came = open.comes_by_domain(lakeside, ROBIN_AT).await;
        assert_eq!(came, SignedUp::NotOpen, "{off}");
        open.run("UPDATE sign_ups SET on_since = now()").await;
        open.run("UPDATE apps SET disabled_at = NULL WHERE id = '{app}'")
            .await;
    }
    assert_eq!(open.members_at(ROBIN_AT).await, "0");
}

#[tokio::test]
async fn it_goes_around_neither_the_makers_domains_nor_an_end_there() {
    let open = open().await;
    let lakeside = open.lets_in(5).await;
    open.set(&only(&["example.com"])).await;
    assert_eq!(open.offered(ROBIN_AT).await, []);
    let came = open.comes_by_domain(lakeside, ROBIN_AT).await;
    assert_eq!(came, SignedUp::WrongDomain);
    open.set(&only(&["example.com", AT])).await;
    let came = open.comes_by_domain(lakeside, ROBIN_AT).await;
    assert_eq!(came, SignedUp::Joined(lakeside));

    let id = format!("SELECT id::text FROM memberships WHERE address = '{ROBIN_AT}'");
    let id = MembershipId::from_uuid(open.value(&id).await.parse().unwrap());
    let by = operator(lakeside);
    open.fixture
        .store
        .end_membership(&by, id, now())
        .await
        .unwrap();
    // Robin is known now, so this is another with the same address as far as digits say.
    assert_eq!(open.offered(ROBIN_AT).await, []);
    let came = open.comes_by_domain(lakeside, ROBIN_AT).await;
    assert_ne!(came, SignedUp::Joined(lakeside));
    assert_eq!(open.members_at(ROBIN_AT).await, "0");
}

#[tokio::test]
async fn whoever_was_ended_there_stays_out_with_a_sign_behind_their_name() {
    for own in [false, true] {
        const TAGGED: &str = "robin+2@lakeside.example";
        const OWN: &str = "robin+3@lakeside.example";
        let open = open().await;
        let lakeside = open.lets_in(5).await;
        if own {
            open.each_their_own().await;
        }
        let came = open.comes_by_domain(lakeside, ROBIN_AT).await;
        assert_eq!(came, SignedUp::Joined(lakeside));
        let (store, app) = (&open.fixture.store, open.fixture.a.app);
        let admin = &open.fixture.b.admin;
        let by = full(store, admin.person, admin.session).await;
        open.run(&format!(
            "INSERT INTO person_emails (id, person_id, address, verified_at)
            VALUES (gen_random_uuid(), '{}', '{OWN}', now())",
            admin.person.as_uuid()
        ))
        .await;
        open.showed(OWN, "sign_in", 7, 1).await;
        let to = SignsUpTo::ByDomain(lakeside);
        let asks = async || {
            let asked = store.asked_at_sign_up(&by, app, &to, OWN, BROWSER, now());
            asked.await.unwrap()
        };
        // What they are asked while Robin is there, and press once Robin has been ended.
        let keeps: Vec<_> = asks()
            .await
            .unwrap()
            .joins
            .opens
            .iter()
            .map(Opens::key)
            .collect();
        let keeps = Keeps {
            shown: keeps.iter().cloned().collect(),
            mine: keeps.into_iter().collect(),
        };

        let id = format!("SELECT id::text FROM memberships WHERE address = '{ROBIN_AT}'");
        let id = MembershipId::from_uuid(open.value(&id).await.parse().unwrap());
        store
            .end_membership(&operator(lakeside), id, now())
            .await
            .unwrap();

        assert_eq!(open.offered(TAGGED).await, []);
        let came = open.comes_by_domain(lakeside, TAGGED).await;
        assert_eq!(came, SignedUp::HasLeft);
        assert_eq!(open.offered("noa@lakeside.example").await, [lakeside]);

        // And who is signed in is offered it with no such address, asked nothing, and not let in.
        let offers = store.joins_by_domain(admin.person, app, OWN, BROWSER, now());
        assert_eq!(offers.await.unwrap(), JoinsByDomain::Nowhere);
        assert_eq!(asks().await.err(), Some(SignedUp::HasLeft));
        let who = WhoSignsUp::Known {
            browser: BROWSER,
            by: &by,
            address: OWN,
            keeps: &keeps,
            passkey: None,
        };
        let came = store.sign_up(&signs(app, &to, who), now()).await;
        assert_eq!(came.unwrap(), SignedUp::HasLeft);
        assert_eq!(open.members_at(OWN).await, "0");
    }
}

#[tokio::test]
async fn of_two_that_prove_one_domain_both_are_offered() {
    let open = open().await;
    let lakeside = open.lets_in(5).await;
    let second = open.lets_in(6).await;
    let mut offered = open.offered(ROBIN_AT).await;
    offered.sort_unstable();
    let mut both = [lakeside, second];
    both.sort_unstable();
    assert_eq!(offered, both);
    let came = open.comes_by_domain(second, ROBIN_AT).await;
    assert_eq!(came, SignedUp::Joined(second));
}

#[tokio::test]
async fn who_is_signed_in_shows_the_address_anew_before_an_organization_is_named() {
    for own in [false, true] {
        let open = open().await;
        let lakeside = open.lets_in(5).await;
        if own {
            open.each_their_own().await;
        }
        let (store, app) = (&open.fixture.store, open.fixture.a.app);
        let admin = &open.fixture.b.admin;
        // An address of theirs that was shown long ago.
        let person = admin.person;
        let by = full(store, person, admin.session).await;
        open.run(&format!(
            "INSERT INTO person_emails (id, person_id, address, verified_at)
            VALUES (gen_random_uuid(), '{}', '{ROBIN_AT}', now() - interval '1 year')",
            person.as_uuid()
        ))
        .await;
        let asks = async || {
            let found = store.joins_by_domain(person, app, ROBIN_AT, BROWSER, now());
            found.await.unwrap()
        };
        assert_eq!(asks().await, JoinsByDomain::ShowAgain);
        let to = SignsUpTo::ByDomain(lakeside);
        let came = known(store, app, &to, &by, ROBIN_AT).await.unwrap();
        assert_ne!(came, SignedUp::Joined(lakeside));

        open.showed(ROBIN_AT, "sign_in", 7, 1).await;
        // Nothing is offered with an address that the app's own domains do not take.
        open.run("UPDATE sign_ups SET domains = '{example.com}'")
            .await;
        assert_eq!(asks().await, JoinsByDomain::Nowhere);
        let both = format!("UPDATE sign_ups SET domains = '{{example.com,{AT}}}'");
        open.run(&both).await;
        let title = "Lakeside Bakery".to_owned();
        let one = ByDomain {
            organization: lakeside,
            title,
        };
        assert_eq!(asks().await, JoinsByDomain::To(vec![one]));
        let came = known(store, app, &to, &by, ROBIN_AT).await.unwrap();
        assert_eq!(came, SignedUp::Joined(lakeside));
        // And then there is nothing more to join.
        assert_eq!(asks().await, JoinsByDomain::Nowhere);
    }
}

impl Open {
    /// Each who signs up to the app makes their own from now on. What was made for it stays.
    async fn each_their_own(&self) {
        self.run("UPDATE sign_ups SET own = true").await;
    }
}

/// Refusal: where each makes their own, a domain lets into no more than it does elsewhere.
#[tokio::test]
async fn where_each_makes_their_own_a_domain_holds_back_whom_it_does_elsewhere() {
    const TAGGED: &str = "robin+2@lakeside.example";
    let open = open().await;
    let lakeside = open.lets_in(5).await;
    open.each_their_own().await;
    assert_eq!(open.offered(ROBIN_AT).await, [lakeside]);
    for (undo, back) in [
        (
            "UPDATE domains SET joins = false",
            "UPDATE domains SET joins = true",
        ),
        (
            "UPDATE sign_ups SET on_since = NULL",
            "UPDATE sign_ups SET on_since = now()",
        ),
        (
            "UPDATE apps SET disabled_at = now()",
            "UPDATE apps SET disabled_at = NULL",
        ),
        // The customer has ended.
        (
            "INSERT INTO organization_ends (organization_id, ended_at)
            SELECT organization_id, now() FROM domains",
            "DELETE FROM organization_ends",
        ),
    ] {
        open.run(undo).await;
        assert_eq!(open.offered(ROBIN_AT).await, [], "{undo}");
        let came = open.comes_by_domain(lakeside, ROBIN_AT).await;
        assert_eq!(came, SignedUp::NotOpen, "{undo}");
        open.run(back).await;
    }
    let came = open.comes_by_domain(lakeside, ROBIN_AT).await;
    assert_eq!(came, SignedUp::Joined(lakeside));

    let id = format!("SELECT id::text FROM memberships WHERE address = '{ROBIN_AT}'");
    let id = MembershipId::from_uuid(open.value(&id).await.parse().unwrap());
    let store = &open.fixture.store;
    store
        .end_membership(&operator(lakeside), id, now())
        .await
        .unwrap();
    assert_eq!(open.offered(TAGGED).await, []);
    let came = open.comes_by_domain(lakeside, TAGGED).await;
    assert_eq!(came, SignedUp::HasLeft);

    // The app's own domains hold here too.
    open.run("UPDATE sign_ups SET domains = '{northwind.example}'")
        .await;
    assert_eq!(open.offered("noa@lakeside.example").await, []);
    let came = open.comes_by_domain(lakeside, "noa@lakeside.example").await;
    assert_eq!(came, SignedUp::WrongDomain);
    open.run("UPDATE sign_ups SET domains = '{}'").await;

    // The customer closes the app.
    open.run(&format!(
        "DELETE FROM app_organizations WHERE served_organization_id = '{}'",
        lakeside.as_uuid()
    ))
    .await;
    assert_eq!(open.offered("noa@lakeside.example").await, []);
    let came = open.comes_by_domain(lakeside, "noa@lakeside.example").await;
    assert_eq!(came, SignedUp::NotOpen);
}

/// Refusal R73: the page looked before. Whom the app was made for, and where it takes people, is looked at again
/// with the press.
#[tokio::test]
async fn nobody_joins_by_a_domain_where_the_app_was_not_made_for_both_or_takes_people_nowhere() {
    let open = open().await;
    let lakeside = open.lets_in(5).await;
    let made = |organization: OrganizationId, made: bool| {
        format!(
            "SET session_replication_role = replica; UPDATE app_organizations
            SET made_for_app = {made} WHERE served_organization_id = '{}'",
            organization.as_uuid()
        )
    };
    let ends = format!(
        "INSERT INTO organization_ends (organization_id, ended_at) VALUES ('{}', now())",
        open.into.as_uuid()
    );
    for (undo, back) in [
        (made(lakeside, false), made(lakeside, true)),
        (made(open.into, false), made(open.into, true)),
        (ends, "DELETE FROM organization_ends".to_owned()),
    ] {
        open.run(&undo).await;
        let came = open.comes_by_domain(lakeside, ROBIN_AT).await;
        assert_eq!(came, SignedUp::NotOpen, "{undo}");
        open.run(&back).await;
    }
    // Nor is the page told of one that the app was not made for.
    open.run(&made(lakeside, false)).await;
    assert_eq!(open.offered(ROBIN_AT).await, []);
    open.run(&made(lakeside, true)).await;
    assert_eq!(open.offered(ROBIN_AT).await, [lakeside]);
    let came = open.comes_by_domain(lakeside, ROBIN_AT).await;
    assert_eq!(came, SignedUp::Joined(lakeside));
}

/// Where each makes their own, whoever is invited chooses. One that has invited them and lets them in by their domain
/// as well is offered once.
#[tokio::test]
async fn one_that_has_invited_them_is_not_offered_again_for_their_domain() {
    let open = open().await;
    let lakeside = open.lets_in(5).await;
    let second = open.lets_in(6).await;
    open.each_their_own().await;
    let (store, app) = (&open.fixture.store, open.fixture.a.app);
    let invitation = NewInvitation {
        address: ROBIN_AT.to_owned(),
        name: None,
        role: Role::Member,
        groups: Vec::new(),
        link: NewLink {
            hash: [9; 32],
            letter: None,
            handed: true,
        },
    };
    let by = operator(lakeside);
    store.invite(&by, &invitation, None, now()).await.unwrap();
    let gives =
        format!("UPDATE invitations SET gives_app = '{{app}}' WHERE address = '{ROBIN_AT}'");
    open.run(&gives).await;

    let code = shown(store, app, ROBIN_AT).await;
    let may = store.may_sign_up(code, WantsInto::Unsaid, now()).await;
    let may = may.unwrap();
    let MaySignUp::Choose {
        offered, by_domain, ..
    } = may
    else {
        panic!("{may:?}")
    };
    let invited: Vec<_> = offered.all.iter().map(|one| one.id).collect();
    let by_domain: Vec<_> = by_domain.iter().map(|one| one.organization).collect();
    assert_eq!((invited, by_domain), (vec![lakeside], vec![second]));
}

/// Refusals R58 and R73: an address that they had there before counts as the one that they had last, also with
/// something behind a `+`.
#[tokio::test]
async fn whoever_was_ended_stays_out_with_a_plus_behind_an_address_from_before() {
    for by_domain in [true, false] {
        let open = open().await;
        let there = if by_domain {
            open.lets_in(5).await
        } else {
            open.set(&only(&[AT])).await;
            open.into
        };
        let to = match by_domain {
            true => SignsUpTo::ByDomain(there),
            false => open.to(),
        };
        let (store, app) = (&open.fixture.store, open.fixture.a.app);
        let came = stranger(store, app, &to, ROBIN_AT).await;
        assert_eq!(came, SignedUp::Joined(there));
        let changed =
            format!("UPDATE memberships SET address = 'rv@{AT}' WHERE address = '{ROBIN_AT}'");
        open.run(&changed).await;
        let id = format!("SELECT id::text FROM memberships WHERE address = 'rv@{AT}'");
        let id = MembershipId::from_uuid(open.value(&id).await.parse().unwrap());
        store
            .end_membership(&operator(there), id, now())
            .await
            .unwrap();
        for address in [
            ROBIN_AT,
            "robin+2@lakeside.example",
            "rv+2@lakeside.example",
        ] {
            let came = stranger(store, app, &to, address).await;
            assert_eq!(came, SignedUp::HasLeft, "{address} {by_domain}");
        }
    }
}
