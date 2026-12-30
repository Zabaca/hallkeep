//! Joining a customer of an app by the domain of one's address (ticket 42g, refusal R73).

use hallkeep_core::{ByDomain, Departures, JoinsByDomain, MaySignUp, MembershipId};

use super::who::{WAIT, only};
use super::*;
use crate::customers::tests::{customer, full, known, shown, stranger};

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
        match store.may_sign_up(code, now()).await.unwrap() {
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
    let open = open().await;
    let lakeside = open.lets_in(5).await;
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
