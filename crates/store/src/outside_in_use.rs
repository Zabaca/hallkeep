//! What is changed of a login by SAML that people come in by, or that somebody is connected to (ticket 45, part g,
//! refusal R69).

use std::fmt::Write as _;

use aws_lc_rs::digest::{SHA256, digest};
use hallkeep_core::{
    Acting, ApprovalFailure, Approvals, Asked, Departures, NewOutsideLogin, OutsideKind,
    OutsideLoginChange, OutsideLoginFailure, OutsideLoginId, OutsideLoginSettings, OutsideLogins,
    Permission, Risk, Role, TakenBecause, TheirCertificate, TheirSaml, TheirSamlChange, Yes,
};
use time::OffsetDateTime;

use crate::approvals::{to_ask, waits};
use crate::error::{Error, Result};
use crate::manage::tests::{agent, inside, key_by};
use crate::testing::{Fixture, Member, Side};

pub(crate) fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

pub(crate) fn failed<T>(why: OutsideLoginFailure) -> Result<T> {
    Err(why.into())
}

pub(crate) fn certificate(of: u8, key: u8) -> TheirCertificate {
    TheirCertificate {
        der: vec![of],
        fingerprint: digest(&SHA256, &[of]).as_ref().try_into().unwrap(),
        key: [key; 32],
        ends_at: now() + time::Duration::days(900),
        added_at: None,
        last_signed_at: None,
        last_tried_by: None,
        signs_people_in: false,
        key_may_be_known: false,
        added_by: None,
    }
}

/// How the login stands before something is changed of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Is {
    On,
    /// It is off, and somebody is connected.
    Connected,
    Off,
}

pub(crate) struct Tried {
    pub fixture: Fixture,
    pub login: OutsideLoginId,
}

impl Tried {
    pub async fn create() -> Self {
        let fixture = Fixture::create().await;
        let of = fixture.a.organization;
        let login = "SELECT id FROM outside_logins WHERE by_saml AND organization_id";
        let login = fixture.database.value(format!("{login} = '{of}'")).await;
        let login = OutsideLoginId::from_uuid(login.parse().unwrap());
        let quick = "UPDATE organizations SET agents_need_approval = false;
            DELETE FROM outside_people";
        fixture.database.run(quick).await;
        Self { fixture, login }
    }

    /// Two certificates of the server's own, of which the first one signed, and how it stands. Tried a moment ago.
    pub async fn set(&self, is: Is) {
        let (of, id) = (self.fixture.a.organization, self.login);
        let mut sql = format!("DELETE FROM outside_certificates WHERE login_id = '{id}';");
        for one in 1..3 {
            write!(
                sql,
                "INSERT INTO outside_certificates (organization_id, login_id, certificate, key_hash, ends_at)
                VALUES ('{of}', '{id}', '\\x0{one}', '\\x{}', now() + interval '900 days');",
                format!("0{one}").repeat(32)
            )
            .unwrap();
        }
        let (off, connected) = match is {
            Is::On => ("NULL", false),
            Is::Connected => ("now()", true),
            Is::Off => ("now()", false),
        };
        write!(
            sql,
            "UPDATE outside_certificates SET last_signed_at = now() WHERE certificate = '\\x01';
            UPDATE outside_logins SET disabled_at = {off}, sign_in = 'https://sso.example.com/in',
                address_in = NULL WHERE id = '{id}';
            UPDATE outside_logins SET tried_at = now() WHERE id = '{id}';
            DELETE FROM outside_people;"
        )
        .unwrap();
        if connected {
            write!(
                sql,
                "INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject,
                    connected_at, by_saml)
                VALUES (gen_random_uuid(), '{of}', '{}', '{id}', 'https://sso.example.com/metadata', 'a', now(), true)",
                self.fixture.a.member.person.as_uuid()
            )
            .unwrap();
        }
        self.fixture.database.run(sql).await;
    }

    pub async fn is(&self) -> OutsideLoginSettings {
        let (store, a) = (&self.fixture.store, &self.fixture.a);
        let by = inside(store, a, &a.admin).await;
        let all = store.outside_logins(&by).await.unwrap();
        all.into_iter().find(|one| one.id == self.login).unwrap()
    }

    /// The change that takes each of these, by what its certificate says, and adds those that are not there.
    async fn asks_for(&self, what: &What) -> OutsideLoginChange {
        let is = self.is().await;
        let there = &is.kind.saml().unwrap().certificates;
        let mut saml = TheirSamlChange::default();
        match what {
            What::Certificates(all, because) => {
                let one = |of: &u8| {
                    let is = there.iter().find(|one| one.der == [*of]);
                    is.cloned().unwrap_or_else(|| certificate(*of, *of))
                };
                saml.certificates = Some(all.iter().map(one).collect());
                saml.taken_because = *because;
            }
            What::Address => saml.sign_in = Some("https://sso.example.com/other".to_owned()),
            What::Attribute => saml.address_in = Some(Some("mail".to_owned())),
        }
        OutsideLoginChange {
            saml,
            ..OutsideLoginChange::default()
        }
    }

    async fn does(&self, by: &Acting, what: &What) -> Result<Vec<u8>> {
        let change = self.asks_for(what).await;
        let store = &self.fixture.store;
        let read = Some(self.is().await.version);
        let changed = store.change_outside_login(by, self.login, read, &change);
        changed.await.map(|is| of(&is.kind))
    }

    pub async fn make_owner(&self, side: &Side, member: &Member) {
        let sql = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{}', '{}', '{}')",
            side.organization, member.membership, side.roles.owner
        );
        self.fixture.database.run(sql).await;
    }
}

fn of(kind: &OutsideKind) -> Vec<u8> {
    let TheirSaml { certificates, .. } = kind.saml().unwrap();
    let mut all: Vec<_> = certificates.iter().map(|one| one.der[0]).collect();
    all.sort_unstable();
    all
}

#[derive(Debug, PartialEq)]
enum What {
    Certificates(&'static [u8], Option<TakenBecause>),
    Address,
    Attribute,
}

const ONE_MORE: What = What::Certificates(&[1, 2, 3], None);
const REPLACED: What = What::Certificates(&[1], Some(TakenBecause::Replaced));
const KNOWN: What = What::Certificates(&[1], Some(TakenBecause::KeyMayBeKnown));

/// Refusal R69: whoever has the key to a certificate comes in as anybody who is connected, an owner too, and at the
/// address they type their password. So both are an owner's word, who has just shown something of their own, from the
/// moment on at which the login is on or somebody is connected. What lets nobody in is an admin's too.
#[tokio::test]
async fn whom_a_login_in_use_believes_is_an_owners_word() {
    let tried = Tried::create().await;
    let (store, a) = (&tried.fixture.store, &tried.fixture.a);
    tried.make_owner(a, &a.member).await;
    let admin = inside(store, a, &a.admin).await;
    let owner = inside(store, a, &a.member).await;
    let (with_key, _) = agent(store, a, "watcher", [5; 32]).await;
    assert_eq!((admin.role(), owner.role()), (Role::Admin, Role::Owner));
    let by_owner = failed(OutsideLoginFailure::ByOwner);
    for is in [Is::On, Is::Connected, Is::Off] {
        for (what, then, owners) in [
            (ONE_MORE, vec![1, 2, 3], true),
            (
                What::Certificates(&[1, 3], Some(TakenBecause::Replaced)),
                vec![1, 3],
                true,
            ),
            (What::Address, vec![1, 2], true),
            (REPLACED, vec![1], false),
            (KNOWN, vec![1], false),
            (What::Attribute, vec![1, 2], false),
        ] {
            let told = format!("{what:?} while {is:?}");
            let owners = owners && is != Is::Off;
            tried.set(is).await;
            let done = tried.does(&admin, &what).await;
            if owners {
                assert_eq!(done, by_owner, "{told}");
                assert_eq!(of(&tried.is().await.kind), [1, 2], "{told}");
            } else {
                assert_eq!(done, Ok(then.clone()), "{told}");
            }
            tried.set(is).await;
            assert_eq!(tried.does(&owner, &what).await, Ok(then.clone()), "{told}");

            // Agents do everything else at once here.
            tried.set(is).await;
            let done = tried.does(&with_key, &what).await;
            if is == Is::Off || matches!(what, What::Attribute) {
                assert_eq!(done, Ok(then), "{told}");
                continue;
            }
            let Asked { needs, risks, .. } = waits(done);
            let (role, risk) = match what {
                _ if owners => (Role::Owner, Risk::BelievesOthers),
                KNOWN => (Role::Admin, Risk::ChangesSignInRules),
                _ => (Role::Admin, Risk::StopsSignIn),
            };
            assert_eq!((needs, risks.first()), (role, Some(&risk)), "{told}");
            assert_eq!(of(&tried.is().await.kind), [1, 2], "{told}");
        }
    }

    // A sign-in from before is no word for any of it.
    let before = format!(
        "SET session_replication_role = replica;
        UPDATE session_proofs SET proven_at = now() - interval '16 minutes' WHERE session_id = '{}'",
        a.member.session.as_uuid()
    );
    tried.fixture.database.run(before).await;
    let again = || Err(Error::from(ApprovalFailure::SignInAgain));
    for is in [Is::On, Is::Connected] {
        for what in [ONE_MORE, What::Address, REPLACED, KNOWN] {
            tried.set(is).await;
            assert_eq!(
                tried.does(&owner, &what).await,
                again(),
                "{what:?} while {is:?}"
            );
        }
    }
    tried.set(Is::Off).await;
    assert_eq!(tried.does(&owner, &ONE_MORE).await, Ok(vec![1, 2, 3]));
}

/// Refusal R69: a new certificate signs nobody out, or it would be put off until nobody comes in. What somebody else may
/// have signed ends, in sessions too.
#[tokio::test]
async fn what_ends_with_a_change_of_a_login_in_use() {
    let tried = Tried::create().await;
    let (store, a) = (&tried.fixture.store, &tried.fixture.a);
    tried.make_owner(a, &a.admin).await;
    let by = inside(store, a, &a.admin).await;
    let edition = format!(
        "SELECT coalesce((SELECT edition::text FROM outside_editions WHERE login_id = '{}'), 'none')",
        tried.login
    );
    let edition = || tried.fixture.database.value(edition.clone());
    for (what, ends) in [
        (ONE_MORE, false),
        (REPLACED, false),
        (
            What::Certificates(&[1, 3], Some(TakenBecause::Replaced)),
            false,
        ),
        (What::Attribute, false),
        (KNOWN, true),
        (
            What::Certificates(&[1, 3], Some(TakenBecause::KeyMayBeKnown)),
            true,
        ),
        (What::Address, true),
    ] {
        tried.set(Is::On).await;
        let was = edition().await;
        tried.does(&by, &what).await.unwrap();
        let is = tried.is().await;
        // Nobody has gone there and back with it as it is now.
        assert!(is.on && is.tried_at.is_none(), "{what:?}");
        assert_eq!(edition().await != was, ends, "{what:?}");
        assert_ne!(edition().await, "none", "{what:?}");
    }
    // One that is off has none, and gets none by it.
    tried.set(Is::Connected).await;
    tried.does(&by, &KNOWN).await.unwrap();
    assert_eq!(edition().await, "none");
}

/// Refusal R69: every certificate with a key that somebody else may have goes with it, and while the login is on one
/// stays. Without a word of why, none goes from a login in use.
#[tokio::test]
async fn a_known_key_goes_whole_and_the_last_certificate_stays() {
    let tried = Tried::create().await;
    let a = &tried.fixture.a;
    let by = inside(&tried.fixture.store, a, &a.admin).await;
    let twins = async |is: Is| {
        tried.set(is).await;
        let sql = format!(
            "INSERT INTO outside_certificates (organization_id, login_id, certificate, key_hash, ends_at)
            SELECT organization_id, login_id, '\\x04', key_hash, ends_at FROM outside_certificates
            WHERE login_id = '{}' AND certificate = '\\x02'",
            tried.login
        );
        tried.fixture.database.run(sql).await;
    };
    let known = Some(TakenBecause::KeyMayBeKnown);
    for is in [Is::On, Is::Connected] {
        twins(is).await;
        let all_but_one = What::Certificates(&[1, 4], known);
        assert_eq!(tried.does(&by, &all_but_one).await, Ok(vec![1]), "{is:?}");
        twins(is).await;
        let no_word = What::Certificates(&[1, 4], None);
        let done = tried.does(&by, &no_word).await;
        assert_eq!(done, failed(OutsideLoginFailure::TakenWhy), "{is:?}");
        let none = What::Certificates(&[], Some(TakenBecause::Replaced));
        let done = tried.does(&by, &none).await;
        let last = failed(OutsideLoginFailure::LastCertificate);
        assert_eq!(done, if is == Is::On { last } else { Ok(vec![]) });
    }
}

/// Refusal R69: a server goes on naming the certificate in its metadata, and whoever reads that again does not put it
/// back. It holds for every login of the organization, also once the one that it was of is gone.
#[tokio::test]
async fn a_key_that_was_said_to_be_known_never_comes_back() {
    let tried = Tried::create().await;
    let (store, a) = (&tried.fixture.store, &tried.fixture.a);
    tried.make_owner(a, &a.admin).await;
    let by = inside(store, a, &a.admin).await;
    let add = async |by: &Acting, one: TheirCertificate| {
        let set = OutsideLoginChange {
            title: Some("Another".to_owned()),
            saml: TheirSamlChange {
                certificates: Some(vec![one]),
                ..TheirSamlChange::default()
            },
            ..OutsideLoginChange::default()
        };
        let new = NewOutsideLogin {
            id: OutsideLoginId::new(),
            kind: OutsideKind::Saml(TheirSaml::default()),
            set,
        };
        store
            .add_outside_login(by, &new, None, now())
            .await
            .map(drop)
    };
    // Which one it is, by its fingerprint.
    let comes_back = |of: u8| {
        let back = certificate(of, 2).fingerprint;
        failed::<Vec<u8>>(OutsideLoginFailure::KeyComesBack(back))
    };
    for is in [Is::On, Is::Connected, Is::Off] {
        let fresh = "DELETE FROM outside_known_keys";
        tried.fixture.database.run(fresh).await;
        // With another reason it can be put back.
        tried.set(is).await;
        tried.does(&by, &REPLACED).await.unwrap();
        let again = What::Certificates(&[1, 2], None);
        assert_eq!(tried.does(&by, &again).await, Ok(vec![1, 2]), "{is:?}");

        tried.does(&by, &KNOWN).await.unwrap();
        for all in [&[1, 2][..], &[1, 2, 3], &[1, 3, 2]] {
            let again = What::Certificates(all, None);
            assert_eq!(tried.does(&by, &again).await, comes_back(2), "{is:?}");
        }
        assert_eq!(of(&tried.is().await.kind), [1], "{is:?}");
        let another = What::Certificates(&[1, 3], None);
        assert_eq!(tried.does(&by, &another).await, Ok(vec![1, 3]), "{is:?}");
    }

    // Another certificate with that key is no other key.
    assert_eq!(add(&by, certificate(9, 2)).await, comes_back(9).map(drop));
    let gone = format!("DELETE FROM outside_logins WHERE id = '{}'", tried.login);
    tried.fixture.database.run(gone).await;
    assert_eq!(add(&by, certificate(2, 2)).await, comes_back(2).map(drop));
    add(&by, certificate(9, 1)).await.unwrap();
    // What one organization says of a key counts there alone.
    let b = &tried.fixture.b;
    let elsewhere = inside(store, b, &b.admin).await;
    add(&elsewhere, certificate(2, 2)).await.unwrap();
    let theirs = store.outside_logins(&elsewhere).await.unwrap();
    let mut theirs = theirs.iter().filter_map(|one| one.kind.saml());
    assert!(theirs.all(|server| server.certificates.iter().all(|one| !one.key_may_be_known)));
}

/// Whoever turns the login on reads on whose word an agent set what. The log has it as well, for as long as it keeps an
/// entry.
#[tokio::test]
async fn an_agent_adds_a_certificate_on_somebodys_word() {
    let tried = Tried::create().await;
    let (store, a) = (&tried.fixture.store, &tried.fixture.a);
    tried.make_owner(a, &a.member).await;
    let admin = inside(store, a, &a.admin).await;
    let owner = inside(store, a, &a.member).await;
    let (with_key, _) = key_by(store, &admin, "watcher", [5; 32]).await;
    assert!(with_key.may(Permission::ChangeOrganization));
    let words = format!(
        "SELECT concat((SELECT added_on_word_of FROM outside_certificates WHERE certificate = '\\x03'
            AND login_id = l.id), ' ', sign_in_set_on_word_of)
        FROM outside_logins l WHERE id = '{}'",
        tried.login
    );
    let words = || tried.fixture.database.value(words.clone());

    // At once, on the word of whoever made its key.
    tried.set(Is::Off).await;
    tried.does(&with_key, &ONE_MORE).await.unwrap();
    tried.does(&with_key, &What::Address).await.unwrap();
    let admins = a.admin.membership;
    assert_eq!(words().await, format!("{admins} {admins}"));

    // On the word of the owner who said yes.
    tried.set(Is::On).await;
    let asked = waits(tried.does(&with_key, &ONE_MORE).await);
    let approval = store.ask(&with_key, &to_ask(asked.clone()), now()).await;
    let yes = store.with_yes(Yes {
        approval: approval.unwrap().id,
        by: owner,
        seen: asked.seen,
    });
    let (change, read) = (tried.asks_for(&ONE_MORE).await, tried.is().await.version);
    let done = yes.change_outside_login(&with_key, tried.login, Some(read), &change);
    assert_eq!(of(&done.await.unwrap().kind), [1, 2, 3]);
    let owners = a.member.membership;
    assert_eq!(words().await, format!("{owners} {admins}"));

    // A person's own is nobody else's.
    tried.set(Is::Off).await;
    tried.does(&admin, &ONE_MORE).await.unwrap();
    tried.does(&admin, &What::Address).await.unwrap();
    assert_eq!(words().await, " ");
}

/// Refusal R74: what an agent puts there once somebody else has said yes is as much of whoever made its key, who may
/// have the other half of the certificate. So the report names the login for both of them.
#[tokio::test]
async fn what_an_agent_put_there_with_a_yes_is_named_when_the_maker_of_its_key_leaves() {
    let mut left_out = Vec::new();
    let both = [false, true];
    for (what, goes_back) in both
        .map(|by| [(ONE_MORE, by), (What::Address, by)])
        .into_iter()
        .flatten()
    {
        let tried = Tried::create().await;
        let (store, a) = (&tried.fixture.store, &tried.fixture.a);
        tried.make_owner(a, &a.member).await;
        tried.make_owner(a, &a.shared).await;
        let admin = inside(store, a, &a.admin).await;
        let owner = inside(store, a, &a.member).await;
        let (with_key, key) = key_by(store, &admin, "watcher", [5; 32]).await;
        if goes_back {
            // An agent of theirs made it.
            let by_agent = format!(
                "SET session_replication_role = replica;
                UPDATE keys SET made_by_agent = agent_id, goes_back_to = made_by_membership, made_by_membership = NULL
                WHERE id = '{}'",
                key.as_uuid()
            );
            tried.fixture.database.run(by_agent).await;
        }
        tried.set(Is::On).await;
        let named = async |who: &Member| {
            let report = store.before_leaving(&owner, who.membership, now()).await;
            let logins = report.unwrap().logins.into_iter();
            logins.map(|one| one.login.id).collect::<Vec<_>>()
        };
        assert_eq!(named(&a.admin).await, [], "{what:?}");

        let asked = waits(tried.does(&with_key, &what).await);
        let approval = store.ask(&with_key, &to_ask(asked.clone()), now()).await;
        let yes = store.with_yes(Yes {
            approval: approval.unwrap().id,
            by: owner.clone(),
            seen: asked.seen,
        });
        let (change, read) = (tried.asks_for(&what).await, tried.is().await.version);
        let done = yes.change_outside_login(&with_key, tried.login, Some(read), &change);
        done.await.unwrap();
        // Somebody who makes a key for the same agent afterwards put nothing there.
        let later = format!(
            "INSERT INTO keys (id, organization_id, agent_id, hash, expires_at, made_by_membership)
            SELECT gen_random_uuid(), organization_id, agent_id, sha256('later'::bytea), expires_at, '{}'
            FROM keys WHERE id = '{}'",
            a.shared.membership,
            key.as_uuid()
        );
        tried.fixture.database.run(later).await;

        assert_eq!(named(&a.member).await, [tried.login], "{what:?}");
        assert_eq!(named(&a.shared).await, [], "{what:?}");
        if named(&a.admin).await != [tried.login] {
            left_out.push((what, goes_back));
        }
    }
    assert_eq!(left_out, []);
}

/// The login is on, and the owner has been here for long and comes in by outside logins alone.
pub(crate) fn by_logins_alone(tried: &Tried) -> String {
    format!(
        "UPDATE outside_logins SET disabled_at = NULL WHERE id = '{}';
        UPDATE memberships SET created_at = now() - interval '30 days';
        UPDATE organizations SET rules = '{{\"methods\": [\"outside_login\", \"passkey\"]}}';
        DELETE FROM passkeys WHERE person_id = '{1}'; DELETE FROM passwords WHERE person_id = '{1}'",
        tried.login,
        tried.fixture.a.member.person.as_uuid()
    )
}

/// Refusal R69: where the owners come in by it alone, none of its certificates goes unless one stays by which somebody
/// came in, or which an owner tried. An admin can have put the other one there, and tried it, themselves.
#[tokio::test]
async fn no_admin_takes_the_owners_way_in_with_its_certificate() {
    let tried = Tried::create().await;
    let (store, a) = (&tried.fixture.store, &tried.fixture.a);
    let (database, id) = (&tried.fixture.database, tried.login);
    tried.make_owner(a, &a.member).await;
    let alone = by_logins_alone(&tried);
    for because in TakenBecause::ALL {
        tried.set(Is::Connected).await;
        database.run(alone.clone()).await;
        let admin = inside(store, a, &a.admin).await;
        let off = store.turn_off_outside_login(&admin, id, &[], now());
        let no_owner = failed(OutsideLoginFailure::NoOwnerLeft);
        assert_eq!(off.await.map(drop), no_owner);

        // The first one signed, and the second one never did, or only when the admin tried it.
        let second = What::Certificates(&[2], Some(because));
        let no_owner = failed(OutsideLoginFailure::NoOwnerLeft);
        assert_eq!(tried.does(&admin, &second).await, no_owner, "{because:?}");
        let signs = async |by: &str| {
            let sql = format!(
                "UPDATE outside_certificates SET last_signed_at = now(), last_tried_by = {by} WHERE certificate = '\\x02'"
            );
            database.run(sql).await;
        };
        signs(&format!("'{}'", a.admin.membership)).await;
        let shows = async || {
            let is = tried.is().await;
            let mut all = is.kind.saml().unwrap().certificates.iter();
            all.find(|one| one.der == [2]).unwrap().signs_people_in
        };
        assert!(!shows().await, "{because:?}");
        let no_owner = failed(OutsideLoginFailure::NoOwnerLeft);
        assert_eq!(tried.does(&admin, &second).await, no_owner, "{because:?}");

        // An owner tried it, or somebody came in by it.
        let by = match because {
            TakenBecause::Replaced => format!("'{}'", a.member.membership),
            TakenBecause::KeyMayBeKnown => "NULL".to_owned(),
        };
        signs(&by).await;
        assert!(shows().await, "{because:?}");
        assert_eq!(
            tried.does(&admin, &second).await.unwrap(),
            [2],
            "{because:?}"
        );
    }

    // One with the key of the one that signed is the server's as well.
    tried.set(Is::Connected).await;
    database.run(alone).await;
    let twin = format!(
        "INSERT INTO outside_certificates (organization_id, login_id, certificate, key_hash, ends_at)
        VALUES ('{}', '{id}', '\\x04', '\\x{}', now() + interval '900 days')",
        a.organization,
        "01".repeat(32)
    );
    database.run(twin).await;
    let admin = inside(store, a, &a.admin).await;
    let to_twin = What::Certificates(&[4], Some(TakenBecause::Replaced));
    assert_eq!(tried.does(&admin, &to_twin).await.unwrap(), [4]);
}

/// Refusal R69: the list that is sent takes the place of what is there, so while it is on it is for what was read.
#[tokio::test]
async fn certificates_of_one_that_is_on_change_only_as_they_were_read() {
    let tried = Tried::create().await;
    let (store, a) = (&tried.fixture.store, &tried.fixture.a);
    tried.make_owner(a, &a.admin).await;
    let owner = inside(store, a, &a.admin).await;
    tried.set(Is::On).await;
    let change = tried.asks_for(&REPLACED).await;
    let does = async |version| {
        let changed = store.change_outside_login(&owner, tried.login, version, &change);
        changed.await.map(|is| of(&is.kind))
    };
    assert_eq!(does(None).await, failed(OutsideLoginFailure::VersionWanted));
    // What replaces no list goes as before.
    let other = tried.asks_for(&What::Attribute).await;
    let other = store.change_outside_login(&owner, tried.login, None, &other);
    let read = other.await.unwrap().version;
    assert_eq!(tried.does(&owner, &ONE_MORE).await.unwrap(), [1, 2, 3]);
    assert!(does(Some(read)).await.is_err());
    assert_eq!(of(&tried.is().await.kind), [1, 2, 3]);
    tried.set(Is::Off).await;
    assert_eq!(does(None).await.unwrap(), [1]);
}

/// Refusal R69: another login that is on is a way in for the owners only once a certificate of it is known to be the
/// server's. Otherwise two steps would do what one may not.
#[tokio::test]
async fn a_login_whose_certificates_never_signed_is_no_other_way_in() {
    let tried = Tried::create().await;
    let (store, a) = (&tried.fixture.store, &tried.fixture.a);
    let database = &tried.fixture.database;
    tried.make_owner(a, &a.member).await;
    let other = "SELECT id FROM outside_logins WHERE NOT by_saml AND organization_id";
    let other = database.value(format!("{other} = '{}'", a.organization));
    let other: uuid::Uuid = other.await.parse().unwrap();
    let both = format!(
        "UPDATE outside_logins SET disabled_at = NULL WHERE id = '{other}';
        INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject, connected_at)
        VALUES (gen_random_uuid(), '{}', '{}', '{other}', 'https://other.example.com', 'b', now())",
        a.organization,
        a.member.person.as_uuid()
    );
    let other = OutsideLoginId::from_uuid(other);
    let admin = inside(store, a, &a.admin).await;
    let turns_off = async || {
        let off = store.turn_off_outside_login(&admin, other, &[], now());
        off.await.map(|is| is.on)
    };

    // The server's own certificate goes, and the owner has the other login.
    tried.set(Is::Connected).await;
    database
        .run([both.clone(), by_logins_alone(&tried)].join(";"))
        .await;
    let second = What::Certificates(&[2], Some(TakenBecause::Replaced));
    assert_eq!(tried.does(&admin, &second).await.unwrap(), [2]);
    let no_owner = failed(OutsideLoginFailure::NoOwnerLeft);
    assert_eq!(turns_off().await, no_owner);
    // Somebody came in by the one that stayed.
    let signs = "UPDATE outside_certificates SET last_signed_at = now()";
    database.run(signs.to_owned()).await;
    assert_eq!(turns_off().await, Ok(false));
}

/// Refusal R69: one that signed long ago shows nothing where the server signed with the other one since. Somebody else
/// who has a key could sign with it to keep it here, so for that reason it is not asked.
#[tokio::test]
async fn one_that_signed_before_the_one_that_goes_is_not_the_servers_new_one() {
    let tried = Tried::create().await;
    let (store, a) = (&tried.fixture.store, &tried.fixture.a);
    let database = &tried.fixture.database;
    tried.make_owner(a, &a.member).await;
    tried.set(Is::Connected).await;
    let long_ago = "UPDATE outside_certificates SET last_signed_at = now() - interval '300 days'
        WHERE certificate = '\\x02'";
    let ready = [&by_logins_alone(&tried), long_ago].join(";");
    database.run(ready).await;
    let admin = inside(store, a, &a.admin).await;
    let goes = |because| What::Certificates(&[2], Some(because));
    let replaced = tried.does(&admin, &goes(TakenBecause::Replaced)).await;
    assert_eq!(replaced, failed(OutsideLoginFailure::NoOwnerLeft));
    let known = goes(TakenBecause::KeyMayBeKnown);
    assert_eq!(tried.does(&admin, &known).await.unwrap(), [2]);
}
