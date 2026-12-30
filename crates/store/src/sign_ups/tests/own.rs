//! Whoever signs up makes an organization of their own (refusals R52 and R57).

use std::collections::BTreeSet;

use hallkeep_core::{
    Customers, FEW_LETTERS_OF_OWN_CUSTOMER, Failure, FullySignedIn, InvitationFailure, Keeps,
    LETTERS_OF_ONE_OWN_CUSTOMER, LETTERS_OF_OWN_CUSTOMERS, Letter, MOST_OWN_CUSTOMERS, Made,
    MailRoute, Management, MembershipId, NewApp, NewAppRole, NewLink, Opens, Organizations,
    PlanFailure, SIGN_UP_OWN, Sessions, SignUpFailure, SignedInBy, Through, WhoSignsUp,
    decide_inside,
};

mod invited;

use super::*;
use crate::customers::tests::{another, full, known, opens_to, second_app, signs};
use crate::manage::tests::key_by;

const OWN: SignUpRulesChange = SignUpRulesChange {
    domains: None,
    waits: None,
    own: Some(true),
    keeps_apart: Some(true),
    version: None,
};

const B: &str = "member-b@example.com";

/// The first app of a fixture, which whoever signs up makes an organization of their own for.
struct Own {
    fixture: Fixture,
}

impl Own {
    async fn create() -> Self {
        let fixture = Fixture::create().await;
        fixture.was_made_by_no_sign_up().await;
        let own = Self { fixture };
        let set = own.set(&OWN).await.unwrap().unwrap();
        assert!(set.rules.own && set.on_since.is_some() && set.into.is_none());
        own
    }

    async fn set(&self, rules: &SignUpRulesChange) -> Result<Option<SignUpSet>> {
        let (store, a) = (&self.fixture.store, &self.fixture.a);
        let by = inside(store, a, &a.admin).await;
        let app = Ref::Id(a.app);
        store
            .let_people_sign_up(&by, &app, None, rules, now())
            .await
    }

    async fn value(&self, sql: &str) -> String {
        let (a, app) = (&self.fixture.a, self.fixture.a.app);
        let sql = sql
            .replace("{app}", &app.to_string())
            .replace("{a}", &a.organization.to_string());
        self.fixture.database.value(sql).await
    }

    async fn how_many(&self) -> u32 {
        let all = self.value("SELECT count(*) FROM organizations").await;
        all.parse().unwrap()
    }

    /// Somebody new, with digits that were right.
    async fn comes(&self, address: &str) -> SignedUp {
        stranger(&self.fixture.store, self.fixture.a.app, &another(), address).await
    }

    /// The same, and who they are in what they have made.
    async fn makes(&self, address: &str) -> Acting {
        let store = &self.fixture.store;
        let came = self.comes(address).await;
        let SignedUp::Joined(id) = came else {
            panic!("{came:?}")
        };
        let person = format!("SELECT person_id FROM memberships WHERE organization_id = '{id}'");
        let person = PersonId::from_uuid(self.value(&person).await.parse().unwrap());
        let mut cookie = [0; 32];
        cookie[..16].copy_from_slice(person.as_uuid().as_bytes());
        let session = store.start_session(person, SignedInBy::EmailCode, cookie, now());
        let session = session.await.unwrap().unwrap();
        let inside = decide_inside(store, person, id, session, now()).await;
        inside.unwrap().unwrap()
    }

    /// The same person as another owner of an organization, however they came to be one.
    async fn owns(&self, by: &Acting, there: OrganizationId) -> Acting {
        let Through::Session { session, .. } = by.through() else {
            panic!("they are signed in")
        };
        let from = by.organization();
        let sql = format!(
            "WITH m AS (INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT gen_random_uuid(), '{there}', person_id, name, address FROM memberships
                WHERE organization_id = '{from}' AND ended_at IS NULL RETURNING id, person_id)
            INSERT INTO membership_roles (organization_id, membership_id, role_id)
            SELECT '{there}', m.id, r.id FROM m, roles r WHERE r.organization_id = '{there}' AND r.key = 'owner'"
        );
        self.fixture.database.run(sql).await;
        let person = format!(
            "SELECT person_id FROM sessions WHERE id = '{}'",
            session.as_uuid()
        );
        let person = PersonId::from_uuid(self.value(&person).await.parse().unwrap());
        let inside = decide_inside(&self.fixture.store, person, there, session, now()).await;
        inside.unwrap().unwrap()
    }

    /// Ends the membership of whoever has this address there, as another owner does.
    async fn ends(&self, by: &Acting, address: &str) {
        let there = by.organization();
        let member = format!(
            "SELECT id FROM memberships
            WHERE organization_id = '{there}' AND address = '{address}' AND ended_at IS NULL"
        );
        let member = MembershipId::from_uuid(self.value(&member).await.parse().unwrap());
        let ended = self.fixture.store.end_membership(by, member, now()).await;
        ended.unwrap();
    }

    /// What the log of the app's organization says of each new customer: whether whoever made it had the app before.
    async fn had_app(&self) -> String {
        let all = "SELECT string_agg(coalesce(details ->> 'had_app', 'false'), ' ' ORDER BY id) FROM audit_log
            WHERE organization_id = '{a}' AND kind = 'organization_made'";
        self.value(all).await
    }

    /// Somebody who belongs elsewhere and is signed in.
    async fn known(&self) -> FullySignedIn {
        let someone = &self.fixture.b.member;
        full(&self.fixture.store, someone.person, someone.session).await
    }

    /// What of their own they say is theirs, from before anything keeps them out.
    async fn keeps(&self, by: &FullySignedIn, address: &str) -> Keeps {
        let (store, app, to) = (&self.fixture.store, self.fixture.a.app, another());
        let asked = store.asked_at_sign_up(by, app, &to, address, BROWSER, now());
        let opens = asked.await.unwrap().unwrap().joins.opens;
        let all: Vec<_> = opens.iter().map(Opens::key).collect();
        Keeps {
            shown: all.iter().cloned().collect(),
            mine: all.into_iter().collect(),
        }
    }

    /// Somebody who is signed in presses the button, whatever the page said.
    async fn presses(&self, by: &FullySignedIn, address: &str, keeps: &Keeps) -> SignedUp {
        let who = WhoSignsUp::Known {
            by,
            address,
            browser: BROWSER,
            keeps,
            passkey: None,
        };
        let new = signs(self.fixture.a.app, &another(), who);
        self.fixture.store.sign_up(&new, now()).await.unwrap()
    }

    async fn asked(&self, by: &FullySignedIn, address: &str) -> Option<SignedUp> {
        let (store, app, to) = (&self.fixture.store, self.fixture.a.app, another());
        let asked = store.asked_at_sign_up(by, app, &to, address, BROWSER, now());
        asked.await.unwrap().err()
    }

    /// Digits of an address that is theirs, which somebody who is signed in has just typed right.
    async fn showed(&self, address: &str) {
        let sql = format!(
            "INSERT INTO email_codes (id, browser_hash, address, purpose, sealed, used_at, shown_until, expires_at)
            VALUES (gen_random_uuid(), decode(repeat('07', 32), 'hex'), '{address}', 'verify',
                'sealed', now(), now() + interval '1 hour', now())"
        );
        self.fixture.database.run(sql).await;
    }

    /// Takes so many of the letters that all of them have together.
    async fn have_used(&self, letters: u32) {
        let every = 24 * 60 * 60 * 1000 / (LETTERS_OF_OWN_CUSTOMERS / 2);
        let sql = format!(
            "UPDATE tries SET held_until = now() + interval '1 millisecond'
                * ({every}::bigint * ({letters}::bigint - {} + 1)),
                kept_until = now() + interval '2 days'
            WHERE kind = 'letters_of_own'",
            LETTERS_OF_OWN_CUSTOMERS / 2
        );
        self.fixture.database.run(sql).await;
    }
}

/// One with a letter of its own by the mail server of the installation.
fn letter_to(address: &str, of: &Acting) -> NewInvitation {
    let id = JobId::new();
    let mut hash = [0; 32];
    hash[..16].copy_from_slice(id.as_uuid().as_bytes());
    let job = NewJob {
        id,
        whose: Whose::Organization(of.organization()),
        app: None,
        key: id.to_string(),
        work: Work::SendMail,
        sealed: Some(vec![1]),
    };
    NewInvitation {
        address: address.to_owned(),
        name: None,
        role: Role::Member,
        groups: Vec::new(),
        link: NewLink {
            hash,
            letter: Some(Letter {
                job,
                through: MailRoute::Installation,
            }),
            handed: false,
        },
    }
}

/// The same to the owner of a customer that is made here.
fn customer_by_letter(app: AppId, address: &str, of: &Acting) -> NewCustomer {
    let mut new = customer(app, 1);
    address.clone_into(&mut new.owner);
    // A mark of its own for each address, as the key ring makes one.
    let mut mark = [0; 32];
    mark.iter_mut()
        .zip(address.bytes())
        .for_each(|(to, from)| *to = from);
    new.owner_mark = Some(mark);
    new.link = letter_to(address, of).link;
    if let Some(letter) = &mut new.link.letter {
        letter.job.whose = Whose::Organization(new.id);
    }
    new
}

fn of_all(refused: &Result<()>) -> bool {
    let all = |why: &InvitationFailure| matches!(why, InvitationFailure::TooManyLettersOfAll(_));
    matches!(refused, Err(Error::Management(Failure::Invitation(why))) if all(why))
}

async fn writes_to(store: &Store, by: &Acting, address: &str) -> Result<()> {
    let new = letter_to(address, by);
    store.invite(by, &new, None, now()).await.map(drop)
}

/// Refusal: nobody makes an organization of their own for an app where that is not turned on, whatever they send.
#[tokio::test]
async fn nobody_makes_a_customer_of_their_own_where_that_is_off() {
    let own = Own::create().await;
    let (store, a) = (&own.fixture.store, &own.fixture.a);
    let by = own.known().await;
    let set = async |sql: &str| {
        let sql = sql.replace("{app}", &a.app.to_string());
        own.fixture.database.run(sql).await;
    };
    let refused = async |what: &str| {
        let before = own.how_many().await;
        assert_eq!(own.comes(ROBIN).await, SignedUp::NotOpen, "{what}");
        assert_eq!(own.asked(&by, B).await, Some(SignedUp::NotOpen), "{what}");
        let done = known(store, a.app, &another(), &by, B).await;
        assert_eq!(done, Ok(SignedUp::NotOpen), "{what}");
        assert_eq!(own.how_many().await, before, "{what}");
    };
    set("UPDATE sign_ups SET on_since = NULL WHERE app_id = '{app}'").await;
    refused("turned off").await;
    set("UPDATE sign_ups SET on_since = now() WHERE app_id = '{app}'").await;
    set("UPDATE apps SET disabled_at = now() WHERE id = '{app}'").await;
    refused("the app is off").await;
    set("UPDATE apps SET disabled_at = NULL WHERE id = '{app}'").await;
    set("DELETE FROM sign_ups WHERE app_id = '{app}'").await;
    refused("never turned on").await;

    // Where all go into one organization, that one is where they go.
    let new = customer(a.app, 1);
    let admin = inside(store, a, &a.admin).await;
    let app = Ref::Id(a.app);
    let on = store.let_people_sign_up(&admin, &app, Some(&new), &AS_IT_IS, now());
    on.await.unwrap().unwrap();
    refused("all go into one").await;
    let into = SignsUpTo::Customer(new.id);
    let joined = stranger(store, a.app, &into, ROBIN).await;
    assert_eq!(joined, SignedUp::Joined(new.id));

    // And that one takes nobody any more once each makes their own.
    own.set(&OWN).await.unwrap().unwrap();
    let late = stranger(store, a.app, &into, "kim@example.com").await;
    assert_eq!(late, SignedUp::NotOpen);
    assert!(matches!(
        own.comes("kim@example.com").await,
        SignedUp::Joined(_)
    ));
}

/// Refusal: the pages before the last button say of an app where each makes their own what that button does: that it
/// takes nobody once its organization has ended, and not with an address that somebody signs in with.
#[tokio::test]
async fn the_pages_say_where_each_makes_their_own() {
    let own = Own::create().await;
    let (store, a) = (&own.fixture.store, &own.fixture.a);
    let may = async |address: &str| {
        let code = shown(store, a.app, address).await;
        store
            .may_sign_up(code, WantsInto::TheirOwn, now())
            .await
            .unwrap()
    };
    let takes = store.takes_people(a.app).await.unwrap().unwrap();
    assert_eq!(takes.into, GoesInto::TheirOwn);
    assert_eq!(takes.owner_title, "Organization a");
    assert!(!takes.waits && !takes.is_for_some);
    let yes = may(ROBIN).await;
    assert!(
        matches!(yes, MaySignUp::Yes { waits: false, .. }),
        "{yes:?}"
    );
    assert_eq!(may(B).await, MaySignUp::NotWithThis);

    let some = SignUpRulesChange {
        domains: Some(BTreeSet::from(["northwind.example".to_owned()])),
        ..AS_IT_IS
    };
    own.set(&some).await.unwrap().unwrap();
    assert!(
        store
            .takes_people(a.app)
            .await
            .unwrap()
            .unwrap()
            .is_for_some
    );
    assert_eq!(may(ROBIN).await, MaySignUp::WrongDomain);

    let ends = format!(
        "INSERT INTO organization_ends (organization_id, ended_at) VALUES ('{}', now())",
        a.organization
    );
    own.fixture.database.run(ends).await;
    assert_eq!(store.takes_people(a.app).await.unwrap(), None);
    assert_eq!(may(ROBIN).await, MaySignUp::NotOpen);
}

/// Refusal: the domains hold for whoever makes an organization of their own as well, new or known. Which ones they are
/// is said to nobody who has not just shown an address.
#[tokio::test]
async fn an_address_of_another_domain_makes_no_customer_of_its_own() {
    let own = Own::create().await;
    let (store, a) = (&own.fixture.store, &own.fixture.a);
    let by = own.known().await;
    let keeps = own.keeps(&by, B).await;
    let only = |domain: &str| SignUpRulesChange {
        domains: Some(BTreeSet::from([domain.to_owned()])),
        ..AS_IT_IS
    };
    own.set(&only("northwind.example")).await.unwrap().unwrap();
    let before = own.how_many().await;
    assert_eq!(own.comes(ROBIN).await, SignedUp::WrongDomain);
    let tries = async || (own.asked(&by, B).await, own.presses(&by, B, &keeps).await);
    let again = (Some(SignedUp::ShowAgain), SignedUp::ShowAgain);
    assert_eq!(tries().await, again);
    own.showed(B).await;
    let wrong = (Some(SignedUp::WrongDomain), SignedUp::WrongDomain);
    assert_eq!(tries().await, wrong);
    // Of an address that is not theirs it says that, and nothing of the domains.
    let other = known(store, a.app, &another(), &by, "kim@northwind.example").await;
    assert_eq!(other, Ok(SignedUp::NotTheirAddress));
    assert_eq!(own.how_many().await, before);

    own.set(&only("example.com")).await.unwrap().unwrap();
    let (asked, done) = tries().await;
    assert!(asked.is_none() && matches!(done, SignedUp::Joined(_)));
    assert!(matches!(own.comes(ROBIN).await, SignedUp::Joined(_)));
}

/// Refusal: it is not turned on without the word that the app keeps its customers apart, nor where somebody would have
/// to say yes, and an agent waits for a person with it, whatever it may do without one.
#[tokio::test]
async fn customers_of_their_own_take_the_makers_word() {
    let fixture = Fixture::create().await;
    fixture.was_made_by_no_sign_up().await;
    fixture.agents_need_no_approval().await;
    let own = Own { fixture };
    let (store, a) = (&own.fixture.store, &own.fixture.a);
    let refused = async |change: &SignUpRulesChange, why| {
        let done = own.set(change).await;
        assert_eq!(done, Err(Failure::SignUp(why).into()), "{change:?}");
        let there = "SELECT count(*) FROM sign_ups WHERE own";
        assert_eq!(own.value(there).await, "0", "{change:?}");
    };
    let without = SignUpRulesChange {
        keeps_apart: None,
        ..OWN
    };
    let app = Ref::Id(a.app);
    let is = store.sign_up_set(&operator(a.organization), &app).await;
    let is = is.unwrap();
    let named: Vec<_> = is.roles.first.iter().map(|role| role.id).collect();
    assert_eq!((named, is.roles.more), (vec![a.app_role], 0));
    let needs = || SignUpFailure::HasToKeepApart(Box::new((is.app.clone(), is.roles.clone())));
    refused(&without, needs()).await;
    let waiting = SignUpRulesChange {
        waits: Some(true),
        ..OWN
    };
    refused(&waiting, SignUpFailure::NobodySaysYes).await;

    let (agent, _) = key_by(store, &operator(a.organization), "robot", [21; 32]).await;
    let by_agent = async |new: Option<&NewCustomer>, change: &SignUpRulesChange| {
        let asked = store.let_people_sign_up(&agent, &app, new, change, now());
        waits(asked.await)
    };
    let asked = by_agent(None, &OWN).await;
    assert_eq!(asked.risks, BTreeSet::from([Risk::OpensToOthers]));
    let on = |event: &Event| matches!(event, Event::SignUpTurnedOn { into: None, .. });
    assert!(asked.events.iter().any(on));

    let invited = async || own.value("SELECT count(*) FROM invitations").await;
    let before = (own.how_many().await, invited().await);
    let set = own.set(&OWN).await.unwrap().unwrap();
    assert!(set.rules.own && set.into.is_none() && set.waiting == 0);
    // Nobody is invited to own anything.
    assert_eq!((own.how_many().await, invited().await), before);

    // The word holds as long as it is on, and is asked for each time it is turned on.
    assert!(own.set(&AS_IT_IS).await.unwrap().is_some());
    let admin = inside(store, a, &a.admin).await;
    store.let_nobody_sign_up(&admin, &app).await.unwrap();
    let again = own.set(&AS_IT_IS).await;
    assert_eq!(again, Err(Failure::SignUp(needs()).into()));

    // Back to one organization for all: that one has to be made, with an owner, and an agent waits with it too.
    own.set(&OWN).await.unwrap().unwrap();
    let one = SignUpRulesChange {
        own: Some(false),
        ..AS_IT_IS
    };
    assert_eq!(own.set(&one).await, Ok(None));
    let new = customer(a.app, 1);
    let asked = by_agent(Some(&new), &one).await;
    assert!(asked.risks.contains(&Risk::OpensToOthers));
    let set = store.let_people_sign_up(&admin, &app, Some(&new), &one, now());
    let set = set.await.unwrap().unwrap();
    assert_eq!(set.into.map(|into| into.id), Some(new.id));
    assert!(!set.rules.own);
    let noted = "SELECT details ->> 'changes' FROM audit_log WHERE kind = 'sign_up_changed'";
    let noted = own.value(noted).await;
    assert!(noted.contains(SIGN_UP_OWN), "{noted}");
}

/// Refusal: while each makes their own nobody goes into the one that was for all, and once that has ended or is gone it
/// changes nothing for them. Before that, they go into the same one again when it is turned back.
#[tokio::test]
async fn while_each_makes_their_own_nobody_goes_into_the_one_for_all() {
    let fixture = Fixture::create().await;
    fixture.was_made_by_no_sign_up().await;
    let own = Own { fixture };
    let (store, a) = (&own.fixture.store, &own.fixture.a);
    let admin = inside(store, a, &a.admin).await;
    let (app, new) = (Ref::Id(a.app), customer(a.app, 1));
    let set = store.let_people_sign_up(&admin, &app, Some(&new), &AS_IT_IS, now());
    assert!(set.await.unwrap().unwrap().on_since.is_some());
    let for_all = SignsUpTo::Customer(new.id);
    let joined = stranger(store, a.app, &for_all, ROBIN).await;
    assert_eq!(joined, SignedUp::Joined(new.id));

    let set = own.set(&OWN).await.unwrap().unwrap();
    assert!(set.rules.own);
    assert_eq!(set.into.map(|into| into.id), Some(new.id));
    let takes = store.takes_people(a.app).await.unwrap().unwrap();
    assert_eq!(takes.into, GoesInto::TheirOwn);
    let kept_out = stranger(store, a.app, &for_all, "kim@example.com").await;
    assert_eq!(kept_out, SignedUp::NotOpen);
    let made = own.comes("lee@example.com").await;
    assert!(
        matches!(made, SignedUp::Joined(id) if id != new.id),
        "{made:?}"
    );

    let one = SignUpRulesChange {
        own: Some(false),
        ..AS_IT_IS
    };
    let set = own.set(&one).await.unwrap().unwrap();
    assert_eq!(set.into.map(|into| into.id), Some(new.id));
    let joined = stranger(store, a.app, &for_all, "kim@example.com").await;
    assert_eq!(joined, SignedUp::Joined(new.id));
    let kept_out = own.comes("sam@example.com").await;
    assert_eq!(kept_out, SignedUp::NotOpen);

    // Turned on like this, the log and whoever is asked for a yes read of no organization that they go into.
    store.let_nobody_sign_up(&admin, &app).await.unwrap();
    own.set(&OWN).await.unwrap().unwrap();
    let noted =
        "SELECT string_agg(coalesce(details -> 'into' ->> 'id', 'their own'), ' ' ORDER BY id)
        FROM audit_log WHERE kind = 'sign_up_turned_on'";
    assert_eq!(own.value(noted).await, format!("{} their own", new.id));
    let ends = format!(
        "INSERT INTO organization_ends (organization_id, ended_at) VALUES ('{}', now())",
        new.id
    );
    own.fixture.database.run(ends).await;
    for (nth, gone) in [false, true].into_iter().enumerate() {
        if gone {
            let long_ago = "SET session_replication_role = replica;
                UPDATE organization_ends SET ended_at = now() - interval '31 days'";
            own.fixture.database.run(long_ago).await;
            assert_eq!(store.remove_ended().await, Ok(vec![new.id]));
        }
        let set = store.sign_up_set(&admin, &app).await.unwrap();
        assert!(set.rules.own && set.on_since.is_some() && set.into.is_none());
        let made = own.comes(&format!("new{nth}@example.com")).await;
        assert!(matches!(made, SignedUp::Joined(_)), "{made:?}");
        // To go back it takes an owner for another one.
        assert_eq!(own.set(&one).await, Ok(None));
    }
}

/// Refusal: what a plan rested on is over by the time that it is done. Where each makes their own they do so by no step
/// that has not the word with it, and all go into one only where there is one.
#[tokio::test]
async fn a_file_sets_nothing_that_rests_on_what_is_over() {
    let fixture = Fixture::create().await;
    fixture.was_made_by_no_sign_up().await;
    let own = Own { fixture };
    let (store, a) = (&own.fixture.store, &own.fixture.a);
    let admin = inside(store, a, &a.admin).await;
    let step = async |change: SignUpRulesChange, opens: bool| {
        let app = store
            .sign_up_set(&admin, &Ref::Id(a.app))
            .await
            .unwrap()
            .app;
        store
            .in_organization(admin.organization(), async |mut tx| {
                tx.sign_up_by_file(&admin, app.clone(), &change, opens, now())
                    .await?;
                Ok((tx, ()))
            })
            .await
    };
    let is =
        "SELECT concat_ws(' ', on_since IS NOT NULL, own) FROM sign_ups WHERE app_id = '{app}'";
    let over = || Err(PlanFailure::Changed(Vec::new()).into());
    let without = SignUpRulesChange {
        keeps_apart: None,
        ..OWN
    };
    let one = SignUpRulesChange {
        own: Some(false),
        ..AS_IT_IS
    };
    let before = own.value(is).await;
    assert!(!before.contains('t'), "{before}");
    assert_eq!(step(AS_IT_IS, true).await, over());
    assert_eq!(step(without.clone(), true).await, over());
    assert_eq!(step(without.clone(), false).await, over());
    assert_eq!(own.value(is).await, before);

    // While it is off the rule alone turns nothing on.
    step(OWN, false).await.unwrap();
    assert_eq!(own.value(is).await, "f t");
    assert_eq!(step(AS_IT_IS, true).await, over());
    step(OWN, true).await.unwrap();
    assert_eq!(own.value(is).await, "t t");
    step(AS_IT_IS, false).await.unwrap();
    assert_eq!(step(one, false).await, over());
    assert_eq!(own.value(is).await, "t t");
}

/// Refusal: a file that has each make their own while the organization for all has ended, and it is off by that alone,
/// turns nothing on.
#[tokio::test]
async fn what_is_off_by_an_end_is_not_on_by_a_rule_of_a_file() {
    let fixture = Fixture::create().await;
    fixture.was_made_by_no_sign_up().await;
    let own = Own { fixture };
    let (store, a) = (&own.fixture.store, &own.fixture.a);
    let admin = inside(store, a, &a.admin).await;
    let (app, new) = (Ref::Id(a.app), customer(a.app, 1));
    let set = store.let_people_sign_up(&admin, &app, Some(&new), &AS_IT_IS, now());
    assert!(set.await.unwrap().unwrap().on_since.is_some());
    let ends = format!(
        "INSERT INTO organization_ends (organization_id, ended_at) VALUES ('{}', now())",
        new.id
    );
    own.fixture.database.run(ends).await;
    let mention = store.sign_up_set(&admin, &app).await.unwrap().app;
    let step = store.in_organization(admin.organization(), async |mut tx| {
        tx.sign_up_by_file(&admin, mention.clone(), &OWN, false, now())
            .await?;
        Ok((tx, ()))
    });
    step.await.unwrap();
    let set = store.sign_up_set(&admin, &app).await.unwrap();
    assert!(set.rules.own && set.on_since.is_none());
}

/// Refusal: one person makes only so many of them for an app, also when two are made at once and when they ended those
/// before.
#[tokio::test]
async fn one_person_makes_only_so_many_customers_of_their_own() {
    let own = Own::create().await;
    let (store, a) = (&own.fixture.store, &own.fixture.a);
    let by = own.known().await;
    let keeps = own.keeps(&by, B).await;
    let one_more = async || own.presses(&by, B, &keeps).await;
    for _ in 1..MOST_OWN_CUSTOMERS {
        assert!(matches!(one_more().await, SignedUp::Joined(_)));
    }
    let ended = "INSERT INTO organization_ends (organization_id, ended_at)
        SELECT organization_id, now() FROM customers_by_sign_up LIMIT 1";
    own.fixture.database.run(ended).await;
    let before = own.how_many().await;
    let both = tokio::join!(one_more(), one_more());
    let both = [both.0, both.1];
    let joined = |came: &&SignedUp| matches!(came, SignedUp::Joined(_));
    assert_eq!(both.iter().filter(joined).count(), 1, "{both:?}");
    assert!(both.contains(&SignedUp::MadeMost), "{both:?}");
    assert_eq!(own.how_many().await, before + 1);

    assert_eq!(own.asked(&by, B).await, Some(SignedUp::MadeMost));
    assert_eq!(one_more().await, SignedUp::MadeMost);
    assert_eq!(own.how_many().await, before + 1);
    // Others make theirs, and so do they for another app.
    assert!(matches!(own.comes(ROBIN).await, SignedUp::Joined(_)));
    let second = second_app(&own.fixture, a).await;
    opens_to(&own.fixture, second, &another()).await;
    let there = known(store, second, &another(), &by, B).await;
    assert!(matches!(there, Ok(SignedUp::Joined(_))));
    // With another address of theirs they make no more.
    let other = "UPDATE person_emails SET address = 'other@example.com' WHERE address = 'member-b@example.com'";
    own.fixture.database.run(other).await;
    let asked = own.asked(&by, "other@example.com").await;
    assert_eq!(asked, Some(SignedUp::MadeMost));
}

/// Refusal: nobody has looked at whoever makes one, and it writes to strangers through the mail server of the
/// installation. So each has a share of the day's letters, and all that were made for the same app have so many
/// together. Whoever has sent few gets theirs all the same.
#[tokio::test]
async fn customers_of_their_own_write_to_only_so_many() {
    let own = Own::create().await;
    let (store, a) = (&own.fixture.store, &own.fixture.a);
    let many = own.makes(ROBIN).await;
    let few = own.makes("kim@example.com").await;
    let count = async || {
        let left = "SELECT count(*) || ' ' || coalesce(max(held_until)::text, '') FROM tries
            WHERE kind = 'letters_of_own'";
        own.value(left).await
    };
    for number in 0..FEW_LETTERS_OF_OWN_CUSTOMER {
        let address = format!("a{number}@example.com");
        writes_to(store, &many, &address).await.unwrap();
    }
    assert!(count().await.starts_with("1 "));

    // All together have used up what there is.
    own.have_used(LETTERS_OF_OWN_CUSTOMERS / 2).await;
    let before = count().await;
    let refused = writes_to(store, &many, "late@example.com").await;
    let Err(Error::Management(Failure::Invitation(InvitationFailure::TooManyLettersOfAll(wait)))) =
        refused
    else {
        panic!("{refused:?}")
    };
    assert!(
        wait > Duration::ZERO && wait < Duration::minutes(4),
        "{wait}"
    );
    assert_eq!(count().await, before);
    let there = "SELECT count(*) FROM invitations WHERE address = 'late@example.com'";
    assert_eq!(own.value(there).await, "0");
    writes_to(store, &few, "first@example.com").await.unwrap();
    // A link that they pass on themselves sends nothing, and so does whoever manages the app not count with them.
    let mut by_hand = letter_to("hand@example.com", &many);
    by_hand.link.letter = None;
    store.invite(&many, &by_hand, None, now()).await.unwrap();
    let admin = inside(store, a, &a.admin).await;
    writes_to(store, &admin, "staff@example.com").await.unwrap();
    // As many again, and then the few wait too.
    own.have_used(LETTERS_OF_OWN_CUSTOMERS).await;
    let refused = writes_to(store, &few, "second@example.com").await;
    assert!(of_all(&refused), "{refused:?}");

    // Those of another app have their own.
    let second = second_app(&own.fixture, a).await;
    opens_to(&own.fixture, second, &another()).await;
    let elsewhere = stranger(store, second, &another(), "sam@example.com").await;
    assert!(matches!(elsewhere, SignedUp::Joined(_)));

    // Its share, whatever the others have left.
    own.have_used(0).await;
    for number in FEW_LETTERS_OF_OWN_CUSTOMER..LETTERS_OF_ONE_OWN_CUSTOMER {
        let address = format!("a{number}@example.com");
        writes_to(store, &many, &address).await.unwrap();
    }
    let before = count().await;
    let refused = writes_to(store, &many, "late@example.com").await;
    let most = InvitationFailure::TooManyLettersOfOwn(LETTERS_OF_ONE_OWN_CUSTOMER);
    assert_eq!(refused, Err(most.into()));
    assert_eq!(count().await, before);
}

/// A letter is counted with the invitation that it is for: what is not saved in the end gives it back. And a copy of
/// one that may have arrived counts as well.
#[tokio::test]
async fn a_letter_of_a_customer_of_their_own_counts_with_what_sends_it() {
    let own = Own::create().await;
    // The database of the tests may say otherwise for all of them.
    let on = "DO $$ BEGIN EXECUTE format('ALTER DATABASE %I SET synchronous_commit = on',
        current_database()); END $$";
    own.fixture.database.run(on).await;
    let store = &crate::testing::open(&own.fixture.database.url()).await;
    let by = own.makes(ROBIN).await;
    writes_to(store, &by, "one@example.com").await.unwrap();
    let held = async || {
        let held = "SELECT held_until FROM tries WHERE kind = 'letters_of_own'";
        own.value(held).await
    };
    let before = held().await;
    // The address is invited already.
    let twice = writes_to(store, &by, "one@example.com").await;
    assert!(twice.is_err());
    let given_up = store.in_organization(by.organization(), async |tx| {
        let app = own.fixture.a.app.as_uuid();
        let (mut tx, next) = tx.counts_with_all_own(app, true, now()).await?;
        assert_eq!(next, None);
        // Whatever is saved with it is on the disk, as any change is.
        let waits = "SELECT current_setting('synchronous_commit')";
        let waits: String = sqlx::query_scalar(waits).fetch_one(tx.connection()).await?;
        assert_eq!(waits, "on");
        Ok((tx.give_up(), ()))
    });
    given_up.await.unwrap();
    assert_eq!(held().await, before);

    let soon = now() + Duration::seconds(1);
    let copies = async |used| {
        own.have_used(used).await;
        let id = "SELECT letter_id FROM invitations WHERE address = 'one@example.com'";
        let id = JobId::from_uuid(own.value(id).await.parse().unwrap());
        let has = store.in_organization(by.organization(), async |tx| {
            tx.has_room_for_copy(id, 1000, soon).await
        });
        has.await.unwrap()
    };
    assert!(copies(LETTERS_OF_OWN_CUSTOMERS / 2).await);
    assert!(!copies(LETTERS_OF_OWN_CUSTOMERS).await);
}

/// Whoever was ended at one customer can make another, and the app knows them by the same id. Whoever keeps the app
/// reads it in its log, and does not read where it was.
#[tokio::test]
async fn whoever_had_the_app_before_is_told_of_with_the_new_customer() {
    let own = Own::create().await;
    let store = &own.fixture.store;
    let sam = own.makes("sam@example.com").await;
    let by = own.known().await;
    let again = async || {
        let came = known(store, own.fixture.a.app, &another(), &by, B).await;
        let Ok(SignedUp::Joined(id)) = came else {
            panic!("{came:?}")
        };
        id
    };
    let first = again().await;
    // They still belong to that one.
    again().await;
    assert_eq!(own.had_app().await, "false false false");
    own.ends(&own.owns(&sam, first).await, B).await;
    again().await;
    assert_eq!(own.had_app().await, "false false false true");

    // Somebody who belongs nowhere any more is somebody new to Hallkeep, with the address that they had.
    let SignedUp::Joined(theirs) = own.comes(ROBIN).await else {
        panic!("they sign up")
    };
    own.ends(&own.owns(&sam, theirs).await, ROBIN).await;
    assert!(matches!(own.comes(ROBIN).await, SignedUp::Joined(_)));
    assert_eq!(own.had_app().await, "false false false true false true");
    // The new customer itself is told nothing of it.
    let elsewhere = "SELECT count(*) FROM audit_log WHERE organization_id <> '{a}'
        AND details ? 'had_app'";
    assert_eq!(own.value(elsewhere).await, "0");
}

/// Refusal: nobody has looked at an organization that came of one by signing up either. What it writes to the owners of
/// customers of its own is of the same share, all of them count for the app that the first came by, and none of them
/// lets others make one each.
#[tokio::test]
async fn what_an_organization_of_their_own_makes_counts_with_it() {
    let own = Own::create().await;
    let store = &own.fixture.store.with_letters_a_day(1000);
    let by = own.makes(ROBIN).await;
    let mine = second_app_of(store, &by).await;
    let one_more = async |number: i64| {
        let new = customer_by_letter(mine, &format!("c{number}@example.com"), &by);
        store
            .make_customer(&by, &new, None, now())
            .await
            .map(|_| new.id)
    };
    let rows = "SELECT string_agg(concat_ws(' ', counts_for = '{app}', app_id = '{app}'), ', ' ORDER BY app_id)
        FROM customers_by_sign_up";
    let few = FEW_LETTERS_OF_OWN_CUSTOMER;
    for number in 0..few / 2 {
        writes_to(store, &by, &format!("a{number}@example.com"))
            .await
            .unwrap();
        one_more(number).await.unwrap();
    }
    // All together have used up what there is, and it has had its few.
    let count = async || {
        let left =
            "SELECT count(*) || ' ' || max(held_until) FROM tries WHERE kind = 'letters_of_own'";
        own.value(left).await
    };
    let held = count().await;
    assert!(held.starts_with("1 "), "{held}");
    own.have_used(LETTERS_OF_OWN_CUSTOMERS).await;
    let (held, before) = (count().await, own.how_many().await);
    assert!(of_all(&one_more(900).await.map(drop)));
    assert!(of_all(&writes_to(store, &by, "late@example.com").await));
    assert_eq!((count().await, own.how_many().await), (held, before));
    // By a link that they pass on themselves it can be made, and is one of them all the same.
    let by_hand = customer(mine, 1);
    store
        .make_customer(&by, &by_hand, None, now())
        .await
        .unwrap();
    let there = store.in_organization(by_hand.id, async |mut tx| {
        let app = tx.counts_for().await?;
        Ok((tx, app))
    });
    let app = own.fixture.a.app.as_uuid();
    let counts = there.await.unwrap().unwrap();
    assert_eq!((counts.app, counts.has_few), (app, false));

    // One share for both.
    own.have_used(0).await;
    for number in few + 1..LETTERS_OF_ONE_OWN_CUSTOMER {
        one_more(number).await.unwrap();
    }
    let most = InvitationFailure::TooManyLettersOfOwn(LETTERS_OF_ONE_OWN_CUSTOMER);
    let (held, before) = (count().await, own.how_many().await);
    assert_eq!(one_more(901).await.map(drop), Err(most.clone().into()));
    let refused = writes_to(store, &by, "late@example.com").await;
    assert_eq!(refused, Err(most.into()));
    assert_eq!((count().await, own.how_many().await), (held, before));
    // A copy of a letter as well.
    let id = "SELECT letter_id FROM invitations WHERE address = 'a0@example.com'";
    let id = JobId::from_uuid(own.value(id).await.parse().unwrap());
    let has = store.in_organization(by.organization(), async |tx| {
        tx.has_room_for_copy(id, 1000, now()).await
    });
    assert!(!has.await.unwrap());

    // Whoever signs up there makes none.
    let app = Ref::Id(mine);
    let on = store.let_people_sign_up(&by, &app, None, &OWN, now()).await;
    assert_eq!(
        on.map(drop),
        Err(Failure::SignUp(SignUpFailure::MadeBySigningUp).into())
    );
    assert_eq!(store.sign_up_set(&by, &app).await.unwrap().on_since, None);
    // They go into one, which is one of these again.
    let for_all = customer(mine, 2);
    let on = store.let_people_sign_up(&by, &app, Some(&for_all), &AS_IT_IS, now());
    assert!(on.await.unwrap().unwrap().on_since.is_some());
    // And were it on, what they made would be too.
    let on = "UPDATE sign_ups SET own = true, into_organization_id = NULL WHERE app_id <> '{app}'";
    let on = on.replace("{app}", &own.fixture.a.app.to_string());
    own.fixture.database.run(on).await;
    let made = stranger(store, mine, &another(), "kim@example.com").await;
    assert!(matches!(made, SignedUp::Joined(_)), "{made:?}");
    let all = own.value(rows).await;
    let each: Vec<_> = all.split(", ").collect();
    // Robin's, Kim's, the two by hand and those by a letter.
    let by_letter = few / 2 + LETTERS_OF_ONE_OWN_CUSTOMER - few - 1;
    assert_eq!(each.len(), 4 + by_letter as usize, "{all}");
    assert!(each.iter().all(|one| one.starts_with('t')), "{all}");
    assert_eq!(each.iter().filter(|one| **one == "t t").count(), 1);
    assert_eq!(each.iter().filter(|one| **one == "t f").count(), 1);

    // What somebody makes at an organization that did not come so is none of them.
    let admin = inside(store, &own.fixture.a, &own.fixture.a.admin).await;
    let looked_at = customer_by_letter(own.fixture.a.app, "owner@example.com", &admin);
    store
        .make_customer(&admin, &looked_at, None, now())
        .await
        .unwrap();
    assert_eq!(own.value(rows).await, all);
}

async fn second_app_of(store: &Store, by: &Acting) -> AppId {
    let new = NewApp {
        name: "mine".to_owned(),
        title: "Mine".to_owned(),
        secret: Some([33; 32]),
        pkce_required: true,
        redirect_addresses: vec!["https://mine.example.com/callback".to_owned()],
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
    let (Made::Now(app) | Made::Before(app)) = store.add_app(by, &new, None, now()).await.unwrap();
    app.id
}

/// Refusal: the few letters that are left for each when all together have none are for whoever signed up. Whoever makes
/// customers by hand, of an app of their own, has them no more often, or one person would use up what everybody has.
#[tokio::test]
async fn customers_made_by_hand_have_no_few_letters_of_their_own() {
    let own = Own::create().await;
    let store = &own.fixture.store;
    let by = own.makes(ROBIN).await;
    writes_to(store, &by, "one@example.com").await.unwrap();
    let mine = second_app_of(store, &by).await;
    let new = customer(mine, 1);
    store.make_customer(&by, &new, None, now()).await.unwrap();
    let there = own.owns(&by, new.id).await;
    // While there are some for all, they write like the others.
    writes_to(store, &there, "two@example.com").await.unwrap();

    own.have_used(LETTERS_OF_OWN_CUSTOMERS / 2).await;
    assert!(of_all(&writes_to(store, &there, "three@example.com").await));
    writes_to(store, &by, "three@example.com").await.unwrap();
    let kim = own.makes("kim@example.com").await;
    writes_to(store, &kim, "first@example.com").await.unwrap();
}

/// Refusal: the same address makes no more of them by ending each, after which whoever comes with it is somebody new.
/// It can again once one of them is removed.
#[tokio::test]
async fn nobody_makes_more_customers_of_their_own_by_ending_each() {
    let own = Own::create().await;
    let store = &own.fixture.store;
    let mut made = Vec::new();
    for number in 0..MOST_OWN_CUSTOMERS {
        // It is the same one in whichever case.
        let address = match number % 2 {
            0 => ROBIN.to_owned(),
            _ => ROBIN.to_ascii_uppercase(),
        };
        let by = own.makes(&address).await;
        let id = by.organization();
        let name = format!("SELECT name FROM organizations WHERE id = '{id}'");
        let name = own.value(&name).await;
        store.end_organization(&by, &name).await.unwrap();
        made.push(id);
    }
    let people = "SELECT count(DISTINCT person_id) FROM customers_by_sign_up";
    assert_eq!(own.value(people).await, MOST_OWN_CUSTOMERS.to_string());
    let before = own.how_many().await;
    assert_eq!(own.comes(ROBIN).await, SignedUp::MadeMost);
    assert_eq!(own.how_many().await, before);
    // Others are told nothing of it, and whoever it belongs to is told at once.
    let known_by = own.known().await;
    assert_ne!(own.asked(&known_by, ROBIN).await, Some(SignedUp::MadeMost));
    let now_theirs = format!(
        "DELETE FROM person_emails WHERE lower(address) = '{ROBIN}';
        UPDATE person_emails SET address = '{ROBIN}' WHERE address = '{B}'"
    );
    own.fixture.database.run(now_theirs).await;
    assert_eq!(own.asked(&known_by, ROBIN).await, Some(SignedUp::MadeMost));
    assert!(matches!(
        own.comes("kim@example.com").await,
        SignedUp::Joined(_)
    ));

    let long_ago = format!(
        "SET session_replication_role = replica;
        UPDATE organization_ends SET ended_at = now() - interval '31 days' WHERE organization_id = '{}'",
        made[0]
    );
    own.fixture.database.run(long_ago).await;
    assert_eq!(store.remove_ended().await, Ok(vec![made[0]]));
    let app = own.fixture.a.app;
    let one_more = known(store, app, &another(), &known_by, ROBIN).await;
    assert!(matches!(one_more, Ok(SignedUp::Joined(_))), "{one_more:?}");
    assert_eq!(own.asked(&known_by, ROBIN).await, Some(SignedUp::MadeMost));
}

/// The log says that somebody had the app before only of whoever could open it there: not of those who belonged to a
/// customer without it, and not of those who had it at an organization that was not made for it.
#[tokio::test]
async fn whoever_only_belonged_to_a_customer_did_not_have_the_app() {
    let given = "INSERT INTO access (id, organization_id, app_id, membership_id)
        VALUES ('{member}', '{there}', '{app}', '{member}')";
    let group = "INSERT INTO groups (id, organization_id, name, title) VALUES ('{app}', '{there}', 'all', 'All');
        INSERT INTO group_members (organization_id, group_id, membership_id)
        VALUES ('{there}', '{app}', '{member}')";
    let by_group = format!(
        "{group}; INSERT INTO access (id, organization_id, app_id, group_id)
        VALUES ('{{member}}', '{{there}}', '{{app}}', '{{app}}')"
    );
    let opened = "INSERT INTO last_chosen (person_id, app_id, chosen) VALUES ('{person}', '{app}', '{there}')";
    let elsewhere = "UPDATE last_chosen SET chosen = gen_random_uuid()";
    let not_made_for = "UPDATE app_organizations SET made_for_app = false WHERE served_organization_id = '{there}'";
    for (how, before, after, is_told) in [
        ("only belonged there", "", "", false),
        // The report on them names this id, and not as an app's.
        ("in a group with the id of the app", group, "", false),
        ("given to them", given, "", true),
        ("by a group", &by_group, "", true),
        ("opened through there", opened, "", true),
        ("opened elsewhere since", given, elsewhere, true),
        ("not made for the app", given, not_made_for, false),
    ] {
        let own = Own::create().await;
        let robin = own.makes(ROBIN).await;
        let member = MembershipId::new();
        let run = async |sql: &str| {
            let person = own.fixture.b.member.person.as_uuid().to_string();
            let other = own.fixture.a.member.person.as_uuid().to_string();
            let sql = sql
                .replace("{there}", &robin.organization().to_string())
                .replace("{member}", &member.to_string())
                .replace("{app}", &own.fixture.a.app.to_string())
                .replace("{person}", &person)
                .replace("{other}", &other);
            own.fixture.database.run(sql).await;
        };
        run(
            "INSERT INTO memberships (id, organization_id, person_id, name, address)
            VALUES ('{member}', '{there}', '{person}', 'Kim', 'member-b@example.com')",
        )
        .await;
        // Somebody else there had it.
        run(
            "INSERT INTO memberships (id, organization_id, person_id, name, address)
            VALUES ('{person}', '{there}', '{other}', 'Sam', 'sam@example.com');
            INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES ('{person}', '{there}', '{app}', '{person}')",
        )
        .await;
        own.ends(&robin, "sam@example.com").await;
        run(before).await;
        own.ends(&robin, B).await;
        run(&format!("SET session_replication_role = replica; {after}")).await;
        let by = own.known().await;
        let came = known(&own.fixture.store, own.fixture.a.app, &another(), &by, B).await;
        assert!(matches!(came, Ok(SignedUp::Joined(_))), "{how}: {came:?}");
        assert_eq!(own.had_app().await, format!("false {is_told}"), "{how}");
    }
}

/// What was set about waiting is there again when all go into one organization again, and does not hold until then.
#[tokio::test]
async fn whoever_waited_waits_again_after_each_made_their_own() {
    let fixture = Fixture::create().await;
    fixture.was_made_by_no_sign_up().await;
    let own = Own { fixture };
    let (store, a) = (&own.fixture.store, &own.fixture.a);
    let admin = inside(store, a, &a.admin).await;
    let (app, new) = (Ref::Id(a.app), customer(a.app, 1));
    let waits = SignUpRulesChange {
        waits: Some(true),
        ..AS_IT_IS
    };
    let set = store.let_people_sign_up(&admin, &app, Some(&new), &waits, now());
    assert!(set.await.unwrap().unwrap().rules.waits_for_a_yes());

    let set = own.set(&OWN).await.unwrap().unwrap();
    assert!(!set.rules.waits_for_a_yes());
    let made = own.makes(ROBIN).await.organization();
    let opens = format!("SELECT count(*) FROM access WHERE organization_id = '{made}'");
    assert_eq!(own.value(&opens).await, "1");
    let by = own.known().await;
    let keeps = own.keeps(&by, B).await;
    let came = own.presses(&by, B, &keeps).await;
    assert!(matches!(came, SignedUp::Joined(_)), "{came:?}");

    let one = SignUpRulesChange {
        own: Some(false),
        ..AS_IT_IS
    };
    let set = own.set(&one).await.unwrap().unwrap();
    assert!(set.rules.waits_for_a_yes());
    let for_all = SignsUpTo::Customer(new.id);
    let joined = stranger(store, a.app, &for_all, "kim@example.com").await;
    assert_eq!(joined, SignedUp::Joined(new.id));
    let asks = format!(
        "SELECT (SELECT count(*) FROM jobs WHERE kind = 'pass_on_asking') || ' '
            || (SELECT count(*) FROM access WHERE organization_id = '{0}' AND membership_id IS NOT NULL)",
        new.id
    );
    assert_eq!(own.value(&asks).await, "1 0");
    // Turned on again as it was, the log says the same of it as the page does.
    store.let_nobody_sign_up(&admin, &app).await.unwrap();
    own.set(&OWN).await.unwrap().unwrap();
    let noted =
        "SELECT string_agg(coalesce(details ->> 'waits', 'false'), ' ' ORDER BY id) FROM audit_log
        WHERE kind = 'sign_up_turned_on'";
    assert_eq!(own.value(noted).await, "true false");
}

/// Whoever changes what holds for signing up is not kept waiting by those who come later, however many there are. They
/// wait behind the change and find what it has set.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_has_its_turn_before_whoever_signs_up_later() {
    let own = Own::create().await;
    let (a, store) = (&own.fixture.a, own.fixture.store.with_connections(20));
    let by = inside(&store, a, &a.admin).await;
    let app = Ref::Id(a.app);
    let only = SignUpRulesChange {
        domains: Some(BTreeSet::from(["northwind.example".to_owned()])),
        ..AS_IT_IS
    };
    let waiting = async |many: &str| {
        let waits = "SELECT count(*) FROM pg_locks WHERE locktype = 'advisory' AND NOT granted
            AND database = (SELECT oid FROM pg_database WHERE datname = current_database())";
        for _ in 0..500 {
            if own.value(waits).await == many {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("{many} do not wait");
    };
    for is_off in [true, false] {
        let on = "UPDATE sign_ups SET on_since = now(), own = true, domains = '{}'";
        own.fixture.database.run(on).await;
        // Somebody who is signing up and not done yet.
        let mut first = store
            .begin(InOrganization::new(a.organization))
            .await
            .unwrap();
        first.signs_up_to(a.app).await.unwrap();
        let change = async {
            if is_off {
                store.let_nobody_sign_up(&by, &app).await.map(drop)
            } else {
                let set = store.let_people_sign_up(&by, &app, None, &only, now());
                set.await.map(drop)
            }
        };
        let later = async {
            waiting("1").await;
            let before = own.how_many().await;
            let one = own.comes(ROBIN);
            let done = async {
                waiting("2").await;
                assert_eq!(own.how_many().await, before);
                drop(first);
            };
            let (came, ()) = tokio::join!(one, done);
            assert_eq!(own.how_many().await, before);
            came
        };
        let (changed, came) = tokio::join!(change, later);
        changed.unwrap();
        let refused = if is_off {
            SignedUp::NotOpen
        } else {
            SignedUp::WrongDomain
        };
        assert_eq!(came, refused);
    }
}

/// Whoever is asked for a yes reads of each role that is for the taking, or how many more there are, and of none of
/// another app.
#[tokio::test]
async fn ten_roles_of_the_app_are_named_and_the_rest_counted() {
    let fixture = Fixture::create().await;
    fixture.was_made_by_no_sign_up().await;
    let own = Own { fixture };
    let (store, a) = (&own.fixture.store, &own.fixture.a);
    let (by, app) = (operator(a.organization), Ref::Id(a.app));
    let role = |n: usize| NewAppRole {
        name: format!("role-{n}"),
        title: format!("Role {n}"),
    };
    for n in 2..=MOST_ROLES_TOLD {
        store
            .add_app_role(&by, &app, &role(n), None, now())
            .await
            .unwrap();
    }
    let set = store.sign_up_set(&by, &app).await.unwrap();
    assert_eq!(
        (set.roles.first.len(), set.roles.more),
        (MOST_ROLES_TOLD, 0)
    );
    for n in [11, 12] {
        store
            .add_app_role(&by, &app, &role(n), None, now())
            .await
            .unwrap();
    }
    let set = store.sign_up_set(&by, &app).await.unwrap();
    let titles: Vec<_> = set
        .roles
        .first
        .iter()
        .map(|role| role.title.as_str())
        .collect();
    assert_eq!(
        (titles[1], titles[9], titles.len()),
        ("Role 2", "Role 10", 10)
    );
    assert_eq!(set.roles.more, 2);

    let second = second_app(&own.fixture, a).await;
    let set = store.sign_up_set(&by, &Ref::Id(second)).await.unwrap();
    assert_eq!(set.roles, RolesToTake::default());
}

/// Who can take a role is said only while each makes their own, and not of those who all go into one organization.
#[tokio::test]
async fn roles_are_for_the_taking_only_while_each_makes_their_own() {
    let fixture = Fixture::create().await;
    fixture.was_made_by_no_sign_up().await;
    let own = Own { fixture };
    let (store, a) = (&own.fixture.store, &own.fixture.a);
    let by = operator(a.organization);
    let taken = async || {
        let apps = [a.app];
        let read = store.read(&by, |mut tx| async move {
            let roles = tx.whoever_signs_up_can_take(&apps).await?;
            Ok((tx, roles))
        });
        let roles = read.await.unwrap().remove(&a.app);
        roles.map_or(0, |roles| roles.first.len())
    };
    let sets = async |values: &str| {
        let sql = format!("UPDATE sign_ups SET {values} WHERE app_id = '{}'", a.app);
        own.fixture.database.run(&sql).await;
    };
    assert_eq!(taken().await, 0);
    own.set(&OWN).await.unwrap().unwrap();
    assert_eq!(taken().await, 1);
    sets("on_since = NULL").await;
    assert_eq!(taken().await, 0);
    sets("on_since = now(), own = false").await;
    assert_eq!(taken().await, 0);
}
