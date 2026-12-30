//! Whoever signs up is invited to a customer of the app already.

use hallkeep_core::{
    GoesInto, InvitedInto, InvitesToApp, Offered, WhoInvited, decide_for_customer,
};

use super::*;
use crate::customers::tests::key;

/// A customer that Kim made by signing up, where others are invited to.
struct Hillside {
    own: Own,
    kim: Acting,
    id: OrganizationId,
}

impl Hillside {
    async fn create() -> Self {
        let own = Own::create().await;
        let kim = own.makes("kim@example.com").await;
        let id = kim.organization();
        Self { own, kim, id }
    }

    async fn run(&self, sql: &str) {
        let sql = sql
            .replace("{app}", &self.own.fixture.a.app.to_string())
            .replace("{there}", &self.id.to_string());
        self.own.fixture.database.run(sql).await;
    }

    /// Invites them there, with the app.
    async fn invites(&self, address: &str, role: Role) {
        let new = NewInvitation {
            role,
            ..letter_to(address, &self.kim)
        };
        let store = &self.own.fixture.store;
        store.invite(&self.kim, &new, None, now()).await.unwrap();
        self.run("UPDATE invitations SET gives_app = '{app}' WHERE organization_id = '{there}'")
            .await;
    }

    fn to(&self) -> SignsUpTo {
        SignsUpTo::Invited(self.id)
    }

    async fn may(&self, address: &str, wants: WantsInto) -> MaySignUp {
        let store = &self.own.fixture.store;
        let code = shown(store, self.own.fixture.a.app, address).await;
        store.may_sign_up(code, wants, now()).await.unwrap()
    }

    /// The one among them that they are told of: this, or none.
    async fn offered(&self, by: &FullySignedIn, address: &str) -> Option<GoesInto> {
        let offered = self.all_offered(by, address).await;
        assert!(offered.all.len() < 2 && !offered.are_more, "{offered:?}");
        offered.all.first().map(InvitedInto::into)
    }

    async fn all_offered(&self, by: &FullySignedIn, address: &str) -> Offered {
        let (store, app) = (&self.own.fixture.store, self.own.fixture.a.app);
        let offered = store.invited_elsewhere(by, app, address, now());
        offered.await.unwrap()
    }

    /// Why the page says no to whoever is signed in and says that they are invited there.
    async fn asked(&self, by: &FullySignedIn, address: &str) -> Option<SignedUp> {
        let (store, app, to) = (&self.own.fixture.store, self.own.fixture.a.app, self.to());
        let asked = store.asked_at_sign_up(by, app, &to, address, BROWSER, now());
        asked.await.unwrap().err()
    }

    /// The button all the same, by somebody who has said what of their own is theirs.
    async fn presses(&self, by: &FullySignedIn, keeps: &Keeps) -> SignedUp {
        let who = WhoSignsUp::Known {
            by,
            address: B,
            browser: BROWSER,
            keeps,
            passkey: None,
        };
        let new = signs(self.own.fixture.a.app, &self.to(), who);
        self.own.fixture.store.sign_up(&new, now()).await.unwrap()
    }

    /// Who is there: the address, whether they are in, their roles and how often they have the app.
    async fn who_is_in(&self) -> String {
        let all = format!(
            "SELECT string_agg(concat_ws(' ', m.address, (m.ended_at IS NULL)::text,
                (SELECT string_agg(r.key, ',') FROM membership_roles h JOIN roles r ON r.id = h.role_id
                    WHERE h.membership_id = m.id),
                (SELECT count(*) FROM access c WHERE c.membership_id = m.id)), '; ' ORDER BY m.id)
            FROM memberships m WHERE m.organization_id = '{}'",
            self.id
        );
        self.own.value(&all).await
    }
}

fn makes_own(may: &MaySignUp) -> bool {
    let into = |takes: &TakesPeople| takes.into == GoesInto::TheirOwn;
    matches!(may, MaySignUp::Yes { takes, invited: None, waits: false, .. } if into(takes))
}

/// Whoever is invited to a customer of the app says first whether they go there or make one of their own, and goes there
/// with what the invitation gives.
#[tokio::test]
async fn whoever_is_invited_to_a_customer_chooses_between_that_and_their_own() {
    let there = Hillside::create().await;
    let (own, app) = (&there.own, there.own.fixture.a.app);
    let store = &own.fixture.store;
    let by = own.known().await;
    let title = "Hillside Garage".to_owned();
    let into = GoesInto::Invited {
        id: there.id,
        title,
    };
    assert!(makes_own(&there.may(ROBIN, WantsInto::Unsaid).await));
    assert_eq!(there.offered(&by, B).await, None);
    there.invites(ROBIN, Role::Admin).await;
    there.invites(B, Role::Member).await;

    for wants in [
        WantsInto::Unsaid,
        WantsInto::Invited(own.fixture.b.organization),
    ] {
        let may = there.may("Robin@Example.com", wants).await;
        let MaySignUp::Choose { takes, offered, .. } = may else {
            panic!("{may:?}")
        };
        assert_eq!(takes.into, GoesInto::TheirOwn);
        let all: Vec<_> = offered.all.iter().map(InvitedInto::into).collect();
        assert_eq!((all, offered.are_more), (vec![into.clone()], false));
    }
    let may = there
        .may("Robin@Example.com", WantsInto::Invited(there.id))
        .await;
    let MaySignUp::Yes {
        takes,
        invited,
        waits,
        ..
    } = may
    else {
        panic!("{may:?}")
    };
    assert_eq!((&takes.into, waits), (&into, false));
    assert_eq!(invited.map(|one| one.role), Some(Role::Admin));
    assert!(makes_own(&there.may(ROBIN, WantsInto::TheirOwn).await));
    assert_eq!(there.offered(&by, B).await, Some(into));

    let organizations = own.how_many().await;
    let joined = stranger(store, app, &there.to(), ROBIN).await;
    assert_eq!(joined, SignedUp::Joined(there.id));
    let joined = known(store, app, &there.to(), &by, B).await;
    assert_eq!(joined, Ok(SignedUp::Joined(there.id)));
    assert_eq!(own.how_many().await, organizations);
    let who = format!("kim@example.com true owner 1; {ROBIN} true admin 1; {B} true 1");
    assert_eq!(there.who_is_in().await, who);

    // One that is not taken keeps nobody from their own.
    there.invites("lee@example.com", Role::Member).await;
    let made = own.comes("lee@example.com").await;
    assert!(
        matches!(made, SignedUp::Joined(id) if id != there.id),
        "{made:?}"
    );
}

/// Refusal: anybody can make a customer and invite whom they like, so none hides another. The oldest stands first, each
/// says who invited, and it is said that there are more than are told of.
#[tokio::test]
async fn no_invitation_hides_another() {
    let there = Hillside::create().await;
    let own = &there.own;
    let by = own.known().await;
    there.invites(ROBIN, Role::Member).await;
    there.invites(B, Role::Member).await;
    let told = async || {
        let known = there.all_offered(&by, B).await;
        let may = there.may(ROBIN, WantsInto::Unsaid).await;
        let MaySignUp::Choose { offered, .. } = may else {
            panic!("{may:?}")
        };
        assert_eq!(known, offered);
        offered
    };
    // The same by others. Letters are sent for the installation, and this one says nothing of who asked for it.
    let invites = async |many: std::ops::Range<u32>| {
        for one in many {
            let by = own.makes(&format!("other{one}@example.com")).await;
            for address in [ROBIN, B] {
                let new = letter_to(address, &by);
                let store = &own.fixture.store;
                store.invite(&by, &new, None, now()).await.unwrap();
            }
        }
        there
            .run(
                "UPDATE invitations SET gives_app = '{app}' WHERE organization_id IN
                    (SELECT served_organization_id FROM app_organizations WHERE app_id = '{app}')",
            )
            .await;
    };
    invites(1..10).await;
    let ten = told().await;
    assert_eq!((ten.all.len(), ten.are_more), (10, false));
    assert_eq!(ten.all[0].id, there.id);
    let by = |offered: &Offered| -> Vec<_> {
        let all = offered.all.iter();
        all.map(|one| one.there.by.clone()).take(2).collect()
    };
    let named = |name: &str| WhoInvited::Person(name.to_owned());
    assert_eq!(by(&ten), [named("Robin Vega"), named("Robin Vega")]);
    invites(10..11).await;
    let more = told().await;
    assert_eq!((&more.all, more.are_more), (&ten.all, true));

    there
        .run("UPDATE invitations SET by_app_key = true WHERE organization_id = '{there}'")
        .await;
    assert_eq!(by(&told().await), [WhoInvited::App, named("Robin Vega")]);
}

/// Refusal: nobody gets into a customer that others made without an invitation there that is open, is for the address
/// that they have shown and brings the app, whatever they send. Nor are they told of any other.
#[tokio::test]
async fn nobody_goes_into_a_customer_that_did_not_invite_them() {
    let there = Hillside::create().await;
    let (own, app) = (&there.own, there.own.fixture.a.app);
    let store = &own.fixture.store;
    let by = own.known().await;
    let keeps = own.keeps(&by, B).await;
    let refused = async |what: &str| {
        let who = there.who_is_in().await;
        assert!(
            makes_own(&there.may(ROBIN, WantsInto::Unsaid).await),
            "{what}"
        );
        assert_eq!(there.offered(&by, B).await, None, "{what}");
        let came = stranger(store, app, &there.to(), ROBIN).await;
        assert_eq!(came, SignedUp::NotOpen, "{what}");
        assert_eq!(there.asked(&by, B).await, Some(SignedUp::NotOpen), "{what}");
        assert_eq!(
            there.presses(&by, &keeps).await,
            SignedUp::NotOpen,
            "{what}"
        );
        assert_eq!(there.who_is_in().await, who, "{what}");
    };
    refused("nobody is invited").await;
    there.invites("lee@example.com", Role::Member).await;
    refused("somebody else is invited").await;
    there.invites(ROBIN, Role::Member).await;
    there.invites(B, Role::Member).await;
    for (what, change, back) in [
        (
            "it does not bring the app",
            "UPDATE invitations SET gives_app = NULL",
            "UPDATE invitations SET gives_app = '{app}'",
        ),
        (
            "it is over",
            "UPDATE invitations SET expires_at = now() - interval '1 second'",
            "UPDATE invitations SET expires_at = now() + interval '1 day'",
        ),
        (
            "it was taken back",
            "UPDATE invitations SET revoked_at = now()",
            "UPDATE invitations SET revoked_at = NULL",
        ),
        (
            "it was used",
            "UPDATE invitations SET used_at = now()",
            "UPDATE invitations SET used_at = NULL",
        ),
        (
            "whoever invited them can do so no more",
            "UPDATE membership_roles SET role_id = (SELECT id FROM roles
                WHERE organization_id = '{there}' AND key = 'auditor' AND app_id IS NULL)
                WHERE organization_id = '{there}'",
            "UPDATE membership_roles SET role_id = (SELECT id FROM roles
                WHERE organization_id = '{there}' AND key = 'owner' AND app_id IS NULL)
                WHERE organization_id = '{there}'",
        ),
        (
            "it is no customer that was made for the app",
            "UPDATE app_organizations SET made_for_app = false WHERE served_organization_id = '{there}'",
            "UPDATE app_organizations SET made_for_app = true WHERE served_organization_id = '{there}'",
        ),
        (
            "it has ended",
            "INSERT INTO organization_ends (organization_id, ended_at) VALUES ('{there}', now())",
            "DELETE FROM organization_ends",
        ),
    ] {
        let as_it_is = "SET session_replication_role = replica; ";
        there.run(&format!("{as_it_is}{change}")).await;
        refused(what).await;
        there.run(&format!("{as_it_is}{back}")).await;
    }

    // Where nobody signs up to the app any more, or all go into one.
    for off in ["on_since = NULL", "own = false"] {
        there.run(&format!("UPDATE sign_ups SET {off}")).await;
        let came = stranger(store, app, &there.to(), ROBIN).await;
        assert_eq!(came, SignedUp::NotOpen, "{off}");
        assert_eq!(there.presses(&by, &keeps).await, SignedUp::NotOpen, "{off}");
        there
            .run("UPDATE sign_ups SET on_since = now(), own = true")
            .await;
    }
    // With all as it was they get in.
    assert!(there.offered(&by, B).await.is_some());
    let came = stranger(store, app, &there.to(), ROBIN).await;
    assert_eq!(came, SignedUp::Joined(there.id));
}

/// Refusal: an address that does not count as theirs tells whoever is signed in of no invitation, and gets them in
/// by none.
#[tokio::test]
async fn nobody_is_told_of_an_invitation_to_somebody_else() {
    let there = Hillside::create().await;
    let (store, app) = (&there.own.fixture.store, there.own.fixture.a.app);
    let by = there.own.known().await;
    there.invites(ROBIN, Role::Owner).await;
    let who = there.who_is_in().await;
    assert_eq!(there.offered(&by, ROBIN).await, None);
    assert_eq!(there.asked(&by, ROBIN).await, Some(SignedUp::NotOpen));
    let came = known(store, app, &there.to(), &by, ROBIN).await;
    assert_ne!(came, Ok(SignedUp::Joined(there.id)));
    assert_eq!(there.who_is_in().await, who);
}

/// Refusal: whoever was ended at a customer is not led back there by signing up, also while an invitation to them is
/// open. Its link says what holds for them.
#[tokio::test]
async fn whoever_was_ended_at_a_customer_does_not_come_back_by_signing_up() {
    let there = Hillside::create().await;
    let (own, app) = (&there.own, there.own.fixture.a.app);
    let store = &own.fixture.store;
    let by = own.known().await;
    for address in [B, ROBIN] {
        there.invites(address, Role::Member).await;
    }
    assert_eq!(
        known(store, app, &there.to(), &by, B).await,
        Ok(SignedUp::Joined(there.id))
    );
    assert_eq!(
        stranger(store, app, &there.to(), ROBIN).await,
        SignedUp::Joined(there.id)
    );
    for address in [B, ROBIN] {
        own.ends(&there.kim, address).await;
    }
    // One to each that is as old as they were there, whatever became of it when they were ended.
    there
        .run(
            "SET session_replication_role = replica;
            UPDATE invitations SET used_at = NULL, revoked_at = NULL",
        )
        .await;
    assert_eq!(there.offered(&by, B).await, None);
    let came = known(store, app, &there.to(), &by, B).await;
    assert_eq!(came, Ok(SignedUp::HasLeft));
    // Also with another address than they had there, and with that of somebody else who was ended.
    let theirs = format!(
        "SELECT id FROM memberships WHERE organization_id = '{}' AND address = '{B}'",
        there.id
    );
    let theirs = own.value(&theirs).await;
    let other = own.fixture.a.member.person.as_uuid();
    for is in [
        "address = 'old@example.com'".to_owned(),
        format!("address = '{B}', person_id = '{other}'"),
        // That one had it before the last one that they had there.
        format!("address = 'old@example.com', earlier_addresses = ARRAY[lower('{B}')]"),
    ] {
        let sets = "SET session_replication_role = replica; UPDATE memberships SET";
        there
            .run(&format!("{sets} {is} WHERE id = '{theirs}'"))
            .await;
        assert_eq!(there.offered(&by, B).await, None, "{is}");
        let keeps = own.keeps(&by, B).await;
        assert_eq!(there.presses(&by, &keeps).await, SignedUp::HasLeft, "{is}");
    }
    let who = there.who_is_in().await;
    // Belonging nowhere any more, whoever comes with this one is somebody new.
    assert!(makes_own(&there.may(ROBIN, WantsInto::Unsaid).await));
    let came = stranger(store, app, &there.to(), ROBIN).await;
    assert_eq!(came, SignedUp::HasLeft);
    assert_eq!(there.who_is_in().await, who);
}

/// Refusal: the app's own server invites by its key, and whoever was ended at a customer comes back by none of those,
/// whatever address it went to, also where that was their own and they belong nowhere any more.
#[tokio::test]
async fn an_invitation_of_the_apps_key_leads_nobody_back_who_was_ended() {
    let there = Hillside::create().await;
    let (own, app) = (&there.own, there.own.fixture.a.app);
    let store = &own.fixture.store;
    let by = own.known().await;
    let a = &own.fixture.a;
    let maker = inside(store, a, &a.admin).await;
    key(store, &maker, Role::Admin, Some(&[app]), 9).await;
    let at = decide_for_customer(store, [9; 32], app, there.id, now()).await;
    let key = at.unwrap().unwrap();
    let invites = async |address: &str| {
        let new = InvitesToApp {
            address: address.to_owned(),
            address_mark: [address.as_bytes()[0]; 32],
            role: None,
            link: NewLink {
                hash: *uuid::Uuid::now_v7()
                    .as_bytes()
                    .repeat(2)
                    .first_chunk()
                    .unwrap(),
                letter: None,
                handed: false,
            },
        };
        store.invite_to_app(&key, &new, now()).await.map(drop)
    };
    for address in [B, ROBIN] {
        invites(address).await.unwrap();
    }
    assert!(there.offered(&by, B).await.is_some());
    let joined = known(store, app, &there.to(), &by, B).await;
    assert_eq!(joined, Ok(SignedUp::Joined(there.id)));
    let joined = stranger(store, app, &there.to(), ROBIN).await;
    assert_eq!(joined, SignedUp::Joined(there.id));
    let who = format!("kim@example.com true owner 1; {B} true 1; {ROBIN} true 1");
    assert_eq!(there.who_is_in().await, who);

    for address in [B, ROBIN] {
        own.ends(&there.kim, address).await;
        // The key is told of nobody who left with an address, so they had another one there.
        let other = format!(
            "SET session_replication_role = replica; UPDATE memberships SET address = 'old.{address}'
            WHERE organization_id = '{{there}}' AND address = '{address}'"
        );
        there.run(&other).await;
        invites(address).await.unwrap();
    }
    let who = there.who_is_in().await;
    assert_eq!(there.offered(&by, B).await, None);
    let keeps = own.keeps(&by, B).await;
    assert_eq!(there.presses(&by, &keeps).await, SignedUp::HasLeft);
    assert!(makes_own(&there.may(ROBIN, WantsInto::Unsaid).await));
    let came = stranger(store, app, &there.to(), ROBIN).await;
    assert_eq!(came, SignedUp::HasLeft);
    assert_eq!(there.who_is_in().await, who);
}

/// Refusal: an app that is removed at the last button takes nobody, and says so as any other that is not open.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_is_removed_meanwhile_takes_nobody() {
    let own = Own::create().await;
    let (store, app) = (&own.fixture.store, own.fixture.a.app);
    let code = shown(store, app, ROBIN).await;
    let before = own.how_many().await;
    let removes = format!(
        "DO $$ BEGIN DELETE FROM access WHERE app_id = '{app}'; DELETE FROM apps WHERE id = '{app}';
        PERFORM pg_sleep(0.6); END $$"
    );
    let comes = async {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        with(store, app, &another(), code).await
    };
    let ((), came) = tokio::join!(own.fixture.database.run(removes), comes);
    assert_eq!(came, SignedUp::NotOpen);
    assert_eq!(own.how_many().await, before);
}
