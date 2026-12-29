//! An app with SAML through the whole of it: held against what SAML asks, saved, found for a request, and
//! opened by somebody who had to sign in first (ticket 32c).

#![cfg(test)]

use hallkeep_core::{
    Acting, Decision, NewSamlApp, PendingRequest, Ref, SamlAddress, SamlApps, SamlAttribute,
    SamlChange, SamlConnection, SamlNameFormat, SamlNameFrom, SamlNaming, SamlOpened, SamlOpening,
    SamlSigned, SamlSource, Visitor, Waiting, decide_access,
};
use hallkeep_keys::KeyRing;
use hallkeep_saml_sign_in::{KeptRequest, app, certificate, fits, new_key};
use hallkeep_store::testing::Fixture;
use time::OffsetDateTime;

const BROWSER: [u8; 32] = [3; 32];

#[tokio::test]
async fn somebody_who_had_to_sign_in_first_comes_to_the_app_that_sent_them() {
    let fixture = Fixture::create().await;
    let (store, a, now) = (&fixture.store, &fixture.a, OffsetDateTime::now_utc());
    let me = &a.member;
    // The organization shows the address that is theirs, as if they had joined with it.
    let show = "DELETE FROM saml_connections; DELETE FROM saml_keys;
        SET session_replication_role = replica;
        UPDATE memberships m SET address = e.address, address_said = true FROM person_emails e
        WHERE e.person_id = m.person_id";
    fixture.database.run(show).await;
    let ring = KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap();
    let by = Acting::operator(a.organization);
    let key = new_key(&ring, a.organization, now).unwrap();

    // Any certificate will do for the app's own.
    let connection = SamlConnection {
        id: "https://slack.example.com".to_owned(),
        addresses: vec![SamlAddress {
            address: "https://one.example.com/saml".to_owned(),
            number: Some(0),
        }],
        certificates: vec![certificate(&key.certificate).unwrap()],
        checks_requests: true,
        naming: SamlNaming {
            format: SamlNameFormat::Email,
            from: SamlNameFrom::Address,
            within: Some("T1".to_owned()),
            meant_for: Some("https://slack.example.com".to_owned()),
        },
        attributes: vec![SamlAttribute {
            name: "groups".to_owned(),
            from: SamlSource::Groups,
        }],
        signed: SamlSigned::Both,
        answers_anyway: false,
    };
    fits(&connection).unwrap();
    let new = NewSamlApp {
        name: "slack".to_owned(),
        title: "Slack".to_owned(),
        launch_address: None,
        needs_full_name: false,
        template: None,
        connection: connection.clone(),
        another_account: false,
    };
    let made = store.add_saml_app(&by, &new, &key, None, now).await;
    let made = made.unwrap().into_inner();
    // The fingerprint too, which Postgres makes of what it has and `saml` of what it read.
    assert_eq!(made.connection, connection);
    fixture
        .database
        .run(format!(
            "INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES (gen_random_uuid(), '{}', '{}', '{}')",
            a.organization, made.app.id, me.membership
        ))
        .await;

    let found = store.saml_apps_called(a.organization, &connection.id).await;
    let found = found.unwrap();
    assert_eq!(found, std::slice::from_ref(&made));
    let kept = KeptRequest {
        owner: made.owner,
        app: made.app.id,
        id: Some("_1".to_owned()),
        address: Some("https://one.example.com/saml".to_owned()),
        relay_state: Some("/channel?a=\"1\"".to_owned()),
        again: false,
        quietly: false,
        proven: true,
        wants: Default::default(),
        // As it is kept, which is to the microsecond.
        at: now.replace_microsecond(now.microsecond()).unwrap(),
    };
    let waits = async || {
        let request = PendingRequest {
            app: Some(made.app.clone()),
            continue_at: "/saml/continue".to_owned(),
            data: kept.data().unwrap(),
        };
        let visitor = Visitor {
            browser: BROWSER,
            also: &[],
            from: None,
            person: None,
        };
        store.keep_request(visitor, &request, now).await.unwrap()
    };
    let come_back = async |id| {
        let waited = store.request(id, BROWSER, now).await.unwrap().unwrap();
        let back = KeptRequest::read(&waited.data).unwrap();
        assert_eq!(back, kept);
        let session = me.session;
        let decision = decide_access(store, me.person, back.app, None, session, now).await;
        let Ok(Decision::Granted(granted)) = decision else {
            panic!("they have access");
        };
        let opening = SamlOpening {
            answers: Some((id, BROWSER)),
            request: back.id.as_deref(),
            address: back.address.as_deref(),
            reference: "r-1",
            may_ask: true,
            not_kept: &[],
        };
        store.open_by_saml(granted, opening, now).await.unwrap()
    };
    let (first, second) = (waits().await, waits().await);
    let SamlOpened::Opened(sign_in) = come_back(first).await else {
        panic!("it is the first");
    };
    assert_eq!(sign_in.app, made);
    assert_eq!(Some(&sign_in.name), sign_in.profile.address.as_ref());
    let set_up = app(&sign_in.app.connection).unwrap();
    let to = kept.to(&set_up).unwrap();
    assert_eq!(Some(to.address()), kept.address.as_deref());
    // Refusal R35. Sent twice, and both waited.
    assert_eq!(come_back(second).await, SamlOpened::SentAgain);

    // It answers somewhere else since, so what waits is for nobody.
    let third = waits().await;
    let change = SamlChange {
        addresses: Some(vec![SamlAddress {
            address: "https://one.example.com/new".to_owned(),
            number: None,
        }]),
        ..SamlChange::default()
    };
    let app = Ref::Id(made.app.id);
    let changed = store.change_saml_app(&by, &app, None, &change);
    changed.await.unwrap();
    assert_eq!(come_back(third).await, SamlOpened::AddressGone);
}
