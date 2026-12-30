//! Who can sign up, and who waits for a yes there.

use std::collections::BTreeSet;

use hallkeep_core::{
    AccessRequest, AccessRequestFilter, Answer, Answers, ApprovalFailure, AskedId, AskedState,
    Asks, Decision, Failure, FullySignedIn, Holder, Keeps, KnownKind, Management, MembershipId,
    NewGroup, Opens, Page, PassesOn, Reason, SessionId, WhoSignsUp, decide_access, decide_inside,
    standing,
};

use super::*;
use crate::customers::tests::{full, signs};
use crate::manage::tests::key_by;

const YES: Answer = Answer::Yes {
    group: None,
    role: None,
};

pub(super) fn only(domains: &[&str]) -> SignUpRulesChange {
    SignUpRulesChange {
        domains: Some(domains.iter().map(|one| (*one).to_owned()).collect()),
        ..AS_IT_IS
    }
}

pub(super) const WAIT: SignUpRulesChange = SignUpRulesChange {
    waits: Some(true),
    ..AS_IT_IS
};

const WAIT_NO_MORE: SignUpRulesChange = SignUpRulesChange {
    waits: Some(false),
    ..AS_IT_IS
};

impl Open {
    pub(super) async fn set(&self, rules: &SignUpRulesChange) -> SignUpSet {
        let (store, a) = (&self.fixture.store, &self.fixture.a);
        let by = inside(store, a, &a.admin).await;
        let app = Ref::Id(a.app);
        let set = store.let_people_sign_up(&by, &app, None, rules, now());
        set.await.unwrap().unwrap()
    }

    /// Somebody new, with digits that were right.
    async fn comes(&self, address: &str) -> SignedUp {
        let app = self.fixture.a.app;
        stranger(&self.fixture.store, app, &self.to(), address).await
    }

    /// What of their own somebody says is theirs, from before anything keeps them out.
    async fn keeps(&self, by: &FullySignedIn, address: &str) -> Keeps {
        let (app, to) = (self.fixture.a.app, self.to());
        let store = &self.fixture.store;
        let asked = store.asked_at_sign_up(by, app, &to, address, BROWSER, now());
        let opens = asked.await.unwrap().unwrap().joins.opens;
        let all: Vec<_> = opens.iter().map(Opens::key).collect();
        Keeps {
            shown: all.iter().cloned().collect(),
            mine: all.into_iter().collect(),
        }
    }

    /// Somebody who is signed in presses the button, whatever the page said.
    async fn as_known(&self, by: &FullySignedIn, address: &str, keeps: &Keeps) -> SignedUp {
        let who = WhoSignsUp::Known {
            by,
            address,
            browser: BROWSER,
            keeps,
            passkey: None,
        };
        let new = signs(self.fixture.a.app, &self.to(), who);
        self.fixture.store.sign_up(&new, now()).await.unwrap()
    }

    /// What the page says to them before they press the button.
    async fn told(&self, by: &FullySignedIn, address: &str) -> std::result::Result<bool, SignedUp> {
        let app = self.fixture.a.app;
        let store = &self.fixture.store;
        let to = self.to();
        let asked = store.asked_at_sign_up(by, app, &to, address, BROWSER, now());
        asked.await.unwrap().map(|asked| asked.waits)
    }

    /// A code for an address that somebody typed right in this browser, `minutes` ago.
    pub(super) async fn showed(&self, address: &str, purpose: &str, browser: u8, minutes: i32) {
        self.run(&format!(
            "INSERT INTO email_codes (id, browser_hash, address, purpose, sealed, used_at, shown_until, expires_at)
            VALUES (gen_random_uuid(), decode(repeat('{browser:02x}', 32), 'hex'), '{address}', '{purpose}',
                'sealed', now() - interval '{minutes} minutes', now() + interval '{} minutes', now())",
            60 - minutes
        ))
        .await;
    }

    async fn passes_on(&self) {
        let jobs = self
            .value(
                "SELECT coalesce(string_agg(person_id || ' ' || (data ->> 'asked'), ',' ORDER BY id), '')
                FROM jobs WHERE kind = 'pass_on_asking' AND done_at IS NULL",
            )
            .await;
        for job in jobs.split(',').filter(|job| !job.is_empty()) {
            let (person, asked) = job.split_once(' ').unwrap();
            let person = PersonId::from_uuid(person.parse().unwrap());
            let asked: AskedId = asked.parse().unwrap();
            let done = self.fixture.store.pass_on_asking(person, asked, now());
            done.await.unwrap();
        }
        self.run("DELETE FROM jobs WHERE kind = 'pass_on_asking'")
            .await;
    }

    async fn waiting(&self, domain: Option<&str>) -> Vec<AccessRequest> {
        let filter = AccessRequestFilter {
            domain: domain.map(str::to_owned),
            ..AccessRequestFilter::default()
        };
        let page = Page {
            after: None,
            limit: 100,
        };
        let by = operator(self.into);
        let all = self
            .fixture
            .store
            .access_requests(&by, &filter, page, now());
        all.await.unwrap().items
    }

    async fn person(&self, address: &str) -> PersonId {
        let person = format!("SELECT person_id FROM memberships WHERE address = '{address}'");
        PersonId::from_uuid(self.value(&person).await.parse().unwrap())
    }

    /// Whether they get into the app with a sign-in of this moment.
    async fn is_open_to(&self, person: PersonId) -> bool {
        let session = SessionId::new();
        let (id, whose) = (session.as_uuid(), person.as_uuid());
        self.run(&format!(
            "INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
            VALUES ('{id}', '{whose}', pg_catalog.sha256('{id}'), now() + interval '1 day');
            INSERT INTO session_proofs (id, session_id, person_id, method, proven_at)
            VALUES (gen_random_uuid(), '{id}', '{whose}', 'passkey', now())"
        ))
        .await;
        let (store, app) = (&self.fixture.store, self.fixture.a.app);
        let mut all = Vec::new();
        for through in [None, Some(self.into)] {
            let decided = decide_access(store, person, app, through, session, now()).await;
            all.push(match decided.unwrap() {
                Decision::Granted(_) => true,
                Decision::Refused(refused) if refused.reason == Reason::NoAccess => false,
                other => panic!("{other:?}"),
            });
        }
        assert_eq!(all[0], all[1]);
        all[0]
    }

    /// Somebody who is signed in, and an admin there.
    async fn an_admin(&self) -> Acting {
        let (store, admin) = (&self.fixture.store, &self.fixture.b.admin);
        let by = full(store, admin.person, admin.session).await;
        let own = "admin-b@example.com";
        let keeps = self.keeps(&by, own).await;
        let came = self.as_known(&by, own, &keeps).await;
        assert_eq!(came, SignedUp::Joined(self.into));
        let by = operator(self.into);
        let id = format!(
            "SELECT id FROM memberships WHERE organization_id = '{{into}}' AND address = '{own}'"
        );
        let id = MembershipId::from_uuid(self.value(&id).await.parse().unwrap());
        store.give_role(&by, id, Role::Admin).await.unwrap();
        let to = Holder::Person(id);
        let app = Ref::Id(self.fixture.a.app);
        let given = store.grant(&by, &app, &to, None, None, now()).await;
        drop(given.unwrap());
        // For whom nobody at the machine itself was asked.
        self.run(
            "UPDATE memberships SET is_stranger = false WHERE address = 'admin-b@example.com'",
        )
        .await;
        let (person, into) = (admin.person, self.into);
        let inside = decide_inside(store, person, into, admin.session, now()).await;
        inside.unwrap().unwrap()
    }

    pub(super) async fn strangers(&self) -> String {
        self.value(
            "SELECT coalesce(string_agg(address, ' ' ORDER BY address), '') FROM memberships
            WHERE is_stranger",
        )
        .await
    }
}

/// Refusal: an address of another domain signs up by no way, unless an admin there has invited it. Digits bring
/// everybody as far as they brought them before, so that nobody learns who uses the app by typing one address after
/// the other.
#[tokio::test]
async fn nobody_signs_up_with_an_address_of_another_domain() {
    let open = Open::create().await;
    let store = &open.fixture.store;
    let set = open.set(&only(&["northwind.example"])).await;
    assert_eq!(set.rules.domains.len(), 1);
    let takes = store.takes_people(open.fixture.a.app).await.unwrap();
    assert!(takes.unwrap().is_for_some);

    for address in [
        "robin@example.com",
        "robin@mail.northwind.example",
        "robin@northwind.example.com",
    ] {
        let code = open.asks(address).await;
        let first = Some(CameTo::SignUp { is_first: true });
        assert_eq!(open.right(code).await, first, "{address}");
        assert_eq!(open.may(code).await, MaySignUp::WrongDomain, "{address}");
        assert_eq!(open.signs_up(code).await, SignedUp::WrongDomain);
    }
    assert_eq!(open.who_is_in().await, "");
    // The first owner is invited, and is at another domain.
    let code = shown(store, open.fixture.a.app, "owner1@example.com").await;
    assert!(matches!(open.may(code).await, MaySignUp::Yes { .. }));
    assert_eq!(open.signs_up(code).await, SignedUp::Joined(open.into));
    let joined = SignedUp::Joined(open.into);
    assert_eq!(open.comes("Kim@NorthWind.Example").await, joined);
    assert_eq!(
        open.who_is_in().await,
        "owner1@example.com true owner 1; Kim@NorthWind.Example true 1"
    );
}

/// Refusal: an address that somebody showed long ago is no word that they read its mail today, so they show it
/// again, in this browser. Until then they do not hear whether it is of a domain that can sign up.
#[tokio::test]
async fn whoever_is_known_shows_the_address_again_where_only_some_can_sign_up() {
    let open = Open::create().await;
    let (store, b) = (&open.fixture.store, &open.fixture.b);
    let own = "member-b@example.com";
    let by = full(store, b.member.person, b.member.session).await;
    assert_eq!(open.told(&by, own).await, Ok(false));
    let keeps = open.keeps(&by, own).await;
    for domain in ["northwind.example", "example.com"] {
        open.set(&only(&[domain])).await;
        open.run("DELETE FROM email_codes").await;
        assert_eq!(open.told(&by, own).await, Err(SignedUp::ShowAgain));
        assert_eq!(open.as_known(&by, own, &keeps).await, SignedUp::ShowAgain);
        // Of another address, in another browser, and too long ago.
        open.showed("someone@example.com", "sign_in", 7, 0).await;
        open.showed(own, "verify", 8, 0).await;
        open.showed(own, "verify", 7, 61).await;
        assert_eq!(open.told(&by, own).await, Err(SignedUp::ShowAgain));
        assert_eq!(open.as_known(&by, own, &keeps).await, SignedUp::ShowAgain);
        assert_eq!(open.who_is_in().await, "");
        open.showed(own, "sign_in", 7, 30).await;
        if domain == "northwind.example" {
            assert_eq!(open.told(&by, own).await, Err(SignedUp::WrongDomain));
            assert_eq!(open.as_known(&by, own, &keeps).await, SignedUp::WrongDomain);
            assert_eq!(open.who_is_in().await, "");
        }
    }
    assert_eq!(open.told(&by, own).await, Ok(false));
    assert_eq!(
        open.as_known(&by, own, &keeps).await,
        SignedUp::Joined(open.into)
    );

    // Digits that were typed right are such a word, and those that were not are none.
    let other = &open.fixture.b.admin;
    let by = full(store, other.person, other.session).await;
    let theirs = "admin-b@example.com";
    let code = MailedCode {
        id: Uuid::now_v7(),
        browser: BROWSER,
        address: theirs.to_owned(),
        purpose: CodeFor::Verify,
        person: Some(other.person),
        app: None,
        account: None,
        sealed: b"sealed".to_vec(),
    };
    let job = JobId::new();
    let job = NewJob {
        id: job,
        whose: Whose::Nobody,
        app: None,
        key: job.to_string(),
        work: Work::SendCode {
            code: code.id,
            signs_up: false,
        },
        sealed: None,
    };
    store.keep_code(&code, &job, None, now()).await.unwrap();
    assert_eq!(open.told(&by, theirs).await, Err(SignedUp::ShowAgain));
    assert!(store.use_code(code.id, now()).await.unwrap().is_some());
    // The row stays for as long as it says so.
    let past = "UPDATE email_codes SET expires_at = now() - interval '5 minutes'";
    open.run(past).await;
    store.remove_expired().await.unwrap();
    assert_eq!(open.told(&by, theirs).await, Ok(false));
}

/// Refusal: whoever was ended stays out where an app takes certain domains, with something behind a `+` as without.
/// Whoever is still there is not refused for it.
#[tokio::test]
async fn whoever_was_ended_there_stays_out_where_an_app_takes_certain_domains() {
    const TAGGED: &str = "robin+2@example.net";
    const OWN: &str = "robin+3@example.net";
    let open = Open::create().await;
    open.set(&only(&["example.net"])).await;
    assert_eq!(
        open.comes("robin@example.net").await,
        SignedUp::Joined(open.into)
    );
    let admin = &open.fixture.b.admin;
    let by = full(&open.fixture.store, admin.person, admin.session).await;
    open.run(&format!(
        "INSERT INTO person_emails (id, person_id, address, verified_at)
        VALUES (gen_random_uuid(), '{}', '{OWN}', now())",
        admin.person.as_uuid()
    ))
    .await;
    open.showed(OWN, "sign_in", 7, 1).await;
    // What they are asked while Robin is there, and press once Robin has been ended.
    let keeps = open.keeps(&by, OWN).await;

    let id = "SELECT id::text FROM memberships WHERE address = 'robin@example.net'";
    let id = MembershipId::from_uuid(open.value(id).await.parse().unwrap());
    let store = &open.fixture.store;
    store
        .end_membership(&operator(open.into), id, now())
        .await
        .unwrap();

    assert_eq!(open.comes(TAGGED).await, SignedUp::HasLeft);
    assert_eq!(open.told(&by, OWN).await, Err(SignedUp::HasLeft));
    assert_eq!(open.as_known(&by, OWN, &keeps).await, SignedUp::HasLeft);
    for still_there in ["noa@example.net", "noa+2@example.net"] {
        assert_eq!(open.comes(still_there).await, SignedUp::Joined(open.into));
    }
}

/// Refusal: what holds is what is set when they press the button, not what the page said.
#[tokio::test]
async fn a_setting_that_changes_before_the_button_holds() {
    let open = Open::create().await;
    let code = shown(&open.fixture.store, open.fixture.a.app, ROBIN).await;
    assert!(matches!(
        open.may(code).await,
        MaySignUp::Yes { waits: false, .. }
    ));
    open.set(&only(&["northwind.example"])).await;
    assert_eq!(open.signs_up(code).await, SignedUp::WrongDomain);
    open.set(&SignUpRulesChange {
        domains: Some(BTreeSet::new()),
        waits: Some(true),
        ..AS_IT_IS
    })
    .await;
    // What they typed is still good.
    assert_eq!(open.signs_up(code).await, SignedUp::Joined(open.into));
    assert_eq!(open.who_is_in().await, "robin@example.com true 0");
}

/// Refusal: whoever waits belongs there and opens nothing, until somebody there gives them access.
#[tokio::test]
async fn nobody_opens_an_app_who_waits_for_a_yes() {
    let open = Open::create().await;
    let (store, a, b) = (&open.fixture.store, &open.fixture.a, &open.fixture.b);
    assert!(open.set(&WAIT).await.rules.waits);
    let joined = SignedUp::Joined(open.into);
    let code = shown(store, a.app, ROBIN).await;
    assert!(matches!(
        open.may(code).await,
        MaySignUp::Yes { waits: true, .. }
    ));
    assert_eq!(open.signs_up(code).await, joined);
    // Somebody known, who had asked for it before they belonged anywhere that has it.
    let own = "member-b@example.com";
    let by = full(store, b.member.person, b.member.session).await;
    let there = Some(open.into);
    let asked = store.ask_for_access(b.member.person, a.app, "Wiki", None, there, now());
    asked.await.unwrap();
    open.passes_on().await;
    assert_eq!(open.told(&by, own).await, Ok(true));
    let keeps = open.keeps(&by, own).await;
    assert_eq!(open.as_known(&by, own, &keeps).await, joined);
    assert_eq!(
        open.who_is_in().await,
        "robin@example.com true 0; member-b@example.com true 0"
    );
    let robin = open.person(ROBIN).await;
    for person in [robin, b.member.person] {
        assert!(!open.is_open_to(person).await);
        let all = store.asked_for(person).await.unwrap();
        for named in [None, there] {
            let stands = standing(&all, a.app, named, now()).unwrap();
            assert_eq!(stands.state(now()), AskedState::Waits);
            assert_eq!(stands.named, there);
        }
        assert_eq!(all.iter().filter(|one| one.app == a.app).count(), 1);
    }
    open.passes_on().await;
    let waiting = open.waiting(None).await;
    assert_eq!(waiting.len(), 2);
    assert!(waiting.iter().all(|one| one.person.is_stranger));
    assert!(waiting.iter().all(|one| one.person.address_is_verified));
    assert_eq!(open.set(&AS_IT_IS).await.waiting, 2);

    // Whoever is invited there was chosen.
    assert_eq!(open.comes("owner1@example.com").await, joined);
    let owner = open.person("owner1@example.com").await;
    assert!(open.is_open_to(owner).await);
    // Somebody who was invited there and asks for the app has not signed up and waits.
    open.run(
        "DELETE FROM access WHERE membership_id = (SELECT id FROM memberships WHERE address = 'owner1@example.com');
        INSERT INTO access_requests (id, organization_id, app_id, membership_id, person_id, created_at, expires_at)
        SELECT gen_random_uuid(), organization_id, '{app}', id, person_id, now(), now() + interval '30 days'
        FROM memberships WHERE address = 'owner1@example.com'",
    )
    .await;
    assert_eq!(open.waiting(None).await.len(), 3);
    assert_eq!(open.set(&AS_IT_IS).await.waiting, 2);

    let by = operator(open.into);
    let one = waiting.iter().find(|one| one.person.address == ROBIN);
    let yes = store.answer_access_request(&by, one.unwrap().id, &YES, now());
    yes.await.unwrap();
    assert!(open.is_open_to(robin).await);
    assert!(!open.is_open_to(b.member.person).await);

    // Turned off, it lets in nobody who waits, and whoever comes then goes past them.
    let set = open.set(&WAIT_NO_MORE).await;
    assert_eq!((set.rules.waits, set.waiting), (false, 1));
    assert!(!open.is_open_to(b.member.person).await);
    assert_eq!(open.comes("lee@example.com").await, joined);
    assert!(open.is_open_to(open.person("lee@example.com").await).await);
}

/// Refusal: with ten answers to wait for nobody can wait for one more, so they are told before they press the button
/// and do not sign up, where nobody would be asked for them.
#[tokio::test]
async fn whoever_waits_for_ten_answers_does_not_sign_up_to_wait() {
    let open = Open::create().await;
    let (store, b) = (&open.fixture.store, &open.fixture.b);
    open.set(&WAIT).await;
    let own = "member-b@example.com";
    let by = full(store, b.member.person, b.member.session).await;
    let keeps = open.keeps(&by, own).await;
    open.run(&format!(
        "DELETE FROM asked_access;
        INSERT INTO asked_access (person_id, app_id, id, app_title, created_at, expires_at)
        SELECT '{}', gen_random_uuid(), gen_random_uuid(), 'Notes', now(), now() + interval '37 days'
        FROM generate_series(1, 10)",
        b.member.person.as_uuid()
    ))
    .await;
    assert_eq!(open.told(&by, own).await, Err(SignedUp::WaitsForMost));
    assert_eq!(
        open.as_known(&by, own, &keeps).await,
        SignedUp::WaitsForMost
    );
    assert_eq!(open.who_is_in().await, "");
    // The one that this takes the place of is none of the ten.
    open.run(
        "SET session_replication_role = replica;
        UPDATE asked_access SET app_id = '{app}', named = '{into}'
        WHERE id = (SELECT id FROM asked_access LIMIT 1)",
    )
    .await;
    assert_eq!(
        open.as_known(&by, own, &keeps).await,
        SignedUp::Joined(open.into)
    );
}

/// Refusal: where risky changes wait for a person, an agent lets nobody in who came from outside without one, by
/// whichever way. Whoever is asked reads who it is, with the address that they have shown.
#[tokio::test]
async fn an_agent_lets_in_whoever_signed_up_from_outside_only_with_a_word() {
    let open = Open::create().await;
    let (store, a) = (&open.fixture.store, &open.fixture.a);
    open.set(&WAIT).await;
    open.comes(ROBIN).await;
    open.passes_on().await;
    let request = open.waiting(None).await.remove(0);
    let by = operator(open.into);
    let (agent, _) = key_by(store, &by, "robot", [21; 32]).await;
    let robin = request.person.id;
    let app = Ref::Id(a.app);

    let group = async |name: &str| {
        let new = NewGroup {
            name: name.to_owned(),
            title: name.to_owned(),
            external_id: None,
        };
        let made = store.add_group(&by, &new, None, now()).await;
        made.unwrap().into_inner().id
    };
    let (with_robin, with_app) = (group("with-robin").await, group("with-app").await);
    // In a group that has no app, they open nothing by it.
    let robins = Ref::Id(with_robin);
    let into = store.add_to_group(&agent, &robins, robin).await;
    into.unwrap();
    let to = Holder::Group(Ref::Id(with_app));
    let given = store.grant(&by, &app, &to, None, None, now()).await;
    drop(given.unwrap());

    let is_told = |asked: &hallkeep_core::Asked| {
        assert_eq!(asked.risks, BTreeSet::from([Risk::LetsInStranger]));
        let mut people = asked.known.iter();
        let who = people.find(|one| one.kind == KnownKind::Person).unwrap();
        assert_eq!(who.id, robin.as_uuid());
        assert_eq!(who.at, [ROBIN]);
        let came = who.came.as_ref().unwrap();
        assert!(came.is_stranger && came.shown);
    };
    let accept = async |by: &Acting| {
        let done = store.answer_access_request(by, request.id, &YES, now());
        done.await.map(drop)
    };
    let to_them = Holder::Person(robin);
    let to_group = Holder::Group(Ref::Id(with_robin));
    let accepted = waits(accept(&agent).await);
    is_told(&accepted);
    for to in [&to_them, &to_group] {
        let given = store.grant(&agent, &app, to, None, None, now()).await;
        is_told(&waits(given.map(drop)));
    }
    let apps = Ref::Id(with_app);
    let into = store.add_to_group(&agent, &apps, robin).await;
    is_told(&waits(into));
    assert!(!open.is_open_to(open.person(ROBIN).await).await);
    assert_eq!(open.strangers().await, ROBIN);

    // Somebody who gives access there says yes, and lets in whom they were shown.
    let admin = open.an_admin().await;
    let ask = async |asked: &hallkeep_core::Asked| {
        let asked = store.ask(&agent, &to_ask(asked.clone()), now()).await;
        asked.unwrap().id
    };
    let id = ask(&accepted).await;
    let yes = store.with_yes(Yes {
        approval: id,
        by: admin.clone(),
        seen: accepted.seen.clone(),
    });
    let rename = async |name: &str| {
        let sql = format!("UPDATE memberships SET name = '{name}' WHERE id = '{robin}'");
        open.run(&sql).await;
    };
    rename("Somebody Else").await;
    let changed = yes.answer_access_request(&agent, request.id, &YES, now());
    let changed = changed.await.map(drop);
    assert!(
        matches!(
            changed,
            Err(Error::Management(Failure::Approval(
                ApprovalFailure::Changed(_)
            )))
        ),
        "{changed:?}"
    );
    assert!(!open.is_open_to(open.person(ROBIN).await).await);
    rename("Robin Vega").await;
    let done = yes.answer_access_request(&agent, request.id, &YES, now());
    drop(done.await.unwrap());
    assert!(open.is_open_to(open.person(ROBIN).await).await);
    assert_eq!(open.strangers().await, "");
    // From then on they are like everybody else, and nobody is asked for them again.
    let given = store.grant(&agent, &app, &to_group, None, None, now());
    drop(given.await.unwrap());
}

/// A person who lets somebody in has looked at who it is, however long ago they signed in. So has whoever turned the
/// questions of agents off.
#[tokio::test]
async fn nobody_is_asked_twice_about_whoever_signed_up() {
    let open = Open::create().await;
    let store = &open.fixture.store;
    open.set(&WAIT).await;
    let admin = open.an_admin().await;
    open.run(
        "SET session_replication_role = replica;
        UPDATE session_proofs SET proven_at = now() - interval '16 minutes'",
    )
    .await;
    open.comes(ROBIN).await;
    open.passes_on().await;
    let id = open.waiting(None).await.remove(0).id;
    let done = store.answer_access_request(&admin, id, &YES, now()).await;
    drop(done.unwrap());
    assert_eq!(open.strangers().await, "");

    open.fixture.agents_need_no_approval().await;
    let by = operator(open.into);
    let (agent, _) = key_by(store, &by, "robot", [21; 32]).await;
    open.comes("kim@example.com").await;
    open.passes_on().await;
    let id = open.waiting(None).await.remove(0).id;
    let done = store.answer_access_request(&agent, id, &YES, now()).await;
    drop(done.unwrap());
    assert_eq!(open.strangers().await, "");

    // Whoever left while they waited comes back only by an invitation, and is no stranger then.
    open.comes("lee@example.com").await;
    assert_eq!(open.strangers().await, "lee@example.com");
    open.run("UPDATE memberships SET ended_at = now() WHERE address = 'lee@example.com'")
        .await;
    assert_eq!(open.strangers().await, "");
}

/// Refusal: the last domain that an agent takes off the list would let everybody in. Whatever lets in more waits for
/// a person, also where agents do everything else at once, and whatever lets in fewer does not.
#[tokio::test]
async fn an_agent_lets_more_people_sign_up_only_with_a_word() {
    let open = Open::create().await;
    open.fixture.agents_need_no_approval().await;
    let (store, a) = (&open.fixture.store, &open.fixture.a);
    let (agent, _) = key_by(store, &operator(a.organization), "robot", [21; 32]).await;
    let app = Ref::Id(a.app);
    let set = async |rules: &SignUpRulesChange| {
        store
            .let_people_sign_up(&agent, &app, None, rules, now())
            .await
    };
    let is = async || {
        let is = store.sign_up_set(&agent, &app).await.unwrap().rules;
        (
            is.domains.into_iter().collect::<Vec<_>>().join(" "),
            is.waits,
        )
    };
    set(&only(&["a.example", "b.example"])).await.unwrap();
    set(&WAIT).await.unwrap();
    set(&only(&["a.example"])).await.unwrap();
    let fewest = ("a.example".to_owned(), true);
    assert_eq!(is().await, fewest);
    for more in [
        only(&[]),
        only(&["a.example", "b.example"]),
        only(&["b.example"]),
        WAIT_NO_MORE,
        SignUpRulesChange {
            waits: Some(false),
            ..only(&["a.example"])
        },
    ] {
        let asked = waits(set(&more).await);
        assert_eq!(asked.risks, BTreeSet::from([Risk::OpensToOthers]));
        assert_eq!(is().await, fewest, "{more:?}");
    }
    let kinds =
        "SELECT string_agg(kind || coalesce(' ' || (details ->> 'changes'), ''), ', ' ORDER BY id)
        FROM audit_log WHERE kind = 'sign_up_changed'";
    let noted = open.value(kinds).await;
    assert_eq!(noted.matches("sign_up_changed").count(), 3, "{noted}");
    assert!(
        noted.contains(r#""from": "a.example b.example""#),
        "{noted}"
    );

    // Off and on again, all of it holds as before, and whoever says yes to that is told what does.
    store.let_nobody_sign_up(&agent, &app).await.unwrap();
    assert_eq!(is().await, fewest);
    let asked = waits(set(&AS_IT_IS).await);
    assert!(asked.events.iter().any(|event| matches!(event,
        Event::SignUpTurnedOn { domains, waits: true, .. } if *domains == ["a.example"])));
}

/// Refusal: when the organization of those who signed up has ended, is gone for good or has closed the app, turning
/// sign-up on again lets in nobody whom the app kept out before. What was set is the app's, and not that one's.
#[tokio::test]
async fn who_can_sign_up_outlasts_the_organization_they_went_into() {
    const ENDS: &str =
        "INSERT INTO organization_ends (organization_id, ended_at) VALUES ('{into}', now())";
    const LONG_AGO: &str = "SET session_replication_role = replica;
        UPDATE organization_ends SET ended_at = now() - interval '31 days'";
    for how in ["ended", "gone", "closed"] {
        let open = Open::create().await;
        let (store, a) = (&open.fixture.store, &open.fixture.a);
        open.set(&only(&["northwind.example"])).await;
        open.set(&WAIT).await;
        let by = inside(store, a, &a.admin).await;
        let app = Ref::Id(a.app);
        if how == "closed" {
            store.close_app(&by, &app, open.into).await.unwrap();
        } else {
            open.run(ENDS).await;
        }
        if how == "gone" {
            open.run(LONG_AGO).await;
            let gone = store.remove_ended().await;
            assert_eq!(gone, Ok(vec![open.into]));
        }
        let stands = |set: &SignUpSet| {
            let domains: Vec<_> = set.rules.domains.iter().map(String::as_str).collect();
            assert_eq!(domains, ["northwind.example"], "{how}");
            assert!(set.rules.waits, "{how}");
        };
        let set = store.sign_up_set(&by, &app).await.unwrap();
        stands(&set);
        assert!(set.on_since.is_none() && set.into.is_none(), "{how}");
        assert_eq!(store.takes_people(a.app).await.unwrap(), None, "{how}");
        // It takes another owner, as the first time.
        let without = store.let_people_sign_up(&by, &app, None, &AS_IT_IS, now());
        assert_eq!(without.await, Ok(None), "{how}");
        let new = customer(a.app, 2);
        let set = store.let_people_sign_up(&by, &app, Some(&new), &AS_IT_IS, now());
        let set = set.await.unwrap().unwrap();
        stands(&set);
        let into = set.into.unwrap().id;
        assert_eq!(into, new.id, "{how}");
        let came = stranger(store, a.app, &SignsUpTo::Customer(into), ROBIN).await;
        assert_eq!(came, SignedUp::WrongDomain, "{how}");
    }
}

/// The letter that somebody waits goes to those who can answer when the first one asks. Where the owner has not joined
/// yet that is nobody, so whoever can from then on gets it then.
#[tokio::test]
async fn whoever_can_answer_last_hears_that_somebody_waits() {
    let mut open = Open::create().await;
    open.fixture.store = open.fixture.store.with_mail(true);
    let letters = async |open: &Open| {
        open.value(
            "SELECT coalesce(string_agg(m.address, ' ' ORDER BY m.address), '') FROM jobs j
            JOIN memberships m ON m.id::text = j.data ->> 'admin'
            WHERE j.kind = 'tell_who_waits' AND j.organization_id = '{into}'",
        )
        .await
    };
    open.set(&WAIT).await;
    open.comes(ROBIN).await;
    open.passes_on().await;
    assert_eq!(letters(&open).await, "");
    open.comes("owner1@example.com").await;
    assert_eq!(letters(&open).await, "owner1@example.com");
    let store = &open.fixture.store;
    let id = "SELECT id FROM memberships WHERE address = 'owner1@example.com'";
    let owner = MembershipId::from_uuid(open.value(id).await.parse().unwrap());
    let told = store.who_waits(open.into, owner, now()).await.unwrap();
    assert_eq!(told.unwrap().first.person.address, ROBIN);

    // Whoever is made one hears it too, once, and whoever could before does not.
    open.run("DELETE FROM jobs").await;
    let by = operator(open.into);
    let id = id.replace("owner1", "robin");
    let robin = MembershipId::from_uuid(open.value(&id).await.parse().unwrap());
    let kim = open.comes("kim@example.com").await;
    assert_eq!(kim, SignedUp::Joined(open.into));
    open.passes_on().await;
    open.run("DELETE FROM jobs").await;
    store.give_role(&by, robin, Role::Helper).await.unwrap();
    let after_helper = letters(&open).await;
    open.run("DELETE FROM jobs").await;
    store.give_role(&by, robin, Role::Admin).await.unwrap();
    let after_admin = letters(&open).await;
    let once = [after_helper, after_admin].concat();
    assert_eq!(once, ROBIN);
}

/// Somebody who sends in many does not hide the others.
#[tokio::test]
async fn who_waits_can_be_looked_up_by_domain() {
    let open = Open::create().await;
    open.set(&WAIT).await;
    for address in ["a@flood.example", "b@Flood.example", ROBIN] {
        open.comes(address).await;
    }
    open.passes_on().await;
    let at = async |domain: Option<&str>| {
        let all = open.waiting(domain).await;
        let all: Vec<_> = all.into_iter().map(|one| one.person.address).collect();
        all.join(" ")
    };
    assert_eq!(at(Some("example.com")).await, ROBIN);
    assert_eq!(
        at(Some("flood.example")).await,
        "a@flood.example b@Flood.example"
    );
    assert_eq!(at(Some("example")).await, "");
    assert_eq!(open.waiting(None).await.len(), 3);
}
