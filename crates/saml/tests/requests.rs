//! What is refused of a request, and what is read of one that is taken.
#![cfg(test)]

mod common;

use common::*;
use hallkeep_saml::{
    AnswerAt, App, Asked, Comparison, LONGEST_ID, LONGEST_RELAY_STATE, LONGEST_REQUEST, NameFormat,
    REQUEST_COUNTS_FOR, Refusal, Request, Requests, Sent, WantedFormat, WantedName, WantedWay,
    Wants,
};
use time::{Duration, OffsetDateTime};

fn taken<'a>(sent: Sent<'_>, app: &'a App) -> Result<Request<'a>, Refusal> {
    at(sent, app, NOW)
}

fn at<'a>(sent: Sent<'_>, app: &'a App, now: OffsetDateTime) -> Result<Request<'a>, Refusal> {
    Asked::read(sent)?.of(app, AT, now)
}

/// Why a document is refused, which is the same whichever way it comes.
fn why(document: &str) -> Option<Refusal> {
    let app = app(Requests::Unchecked);
    let query = query(document);
    let by_redirect = taken(Sent::Redirect { query: &query }, &app).err();
    let form = form(document);
    let by_post = Sent::Post {
        request: &form,
        relay_state: None,
    };
    assert_eq!(by_redirect, taken(by_post, &app).err(), "{document}");
    by_redirect
}

fn why_query(query: &str, app: &App) -> Option<Refusal> {
    taken(Sent::Redirect { query }, app).err()
}

#[test]
fn what_an_app_asks_is_read() {
    let app = app(Requests::Unchecked);
    let document = request(r#"ForceAuthn="true" IsPassive="1""#);
    let query = format!("{}&RelayState=a%20b%2Bc%26%C3%AB", query(&document));
    let asked = Asked::read(Sent::Redirect { query: &query }).unwrap();
    assert_eq!(asked.issuer(), WIKI);
    let request = asked.of(&app, AT, NOW).unwrap();
    assert_eq!(request.id, "_a1");
    assert_eq!(request.to.address(), WIKI_AT);
    assert_eq!(request.to.app().id(), WIKI);
    assert_eq!(request.relay_state.as_deref(), Some("a b+c&ë"));
    assert!(request.again && request.quietly && !request.proven);

    let form = form(&common::request(""));
    let sent = Sent::Post {
        request: &form,
        relay_state: Some("as it is %20"),
    };
    let request = taken(sent, &app).unwrap();
    assert_eq!(request.relay_state.as_deref(), Some("as it is %20"));
    assert!(!request.again && !request.quietly && !request.proven);
}

#[test]
fn an_answer_goes_only_to_an_address_the_app_registered() {
    let app = app(Requests::Unchecked);
    let to = |more: &str| {
        let query = query(&request(more));
        taken(Sent::Redirect { query: &query }, &app).map(|asked| asked.to.address().to_owned())
    };
    let named = |address: &str| to(&format!(r#"AssertionConsumerServiceURL="{address}""#));
    for own in addresses() {
        assert_eq!(named(&own.address), Ok(own.address.clone()));
    }
    assert_eq!(
        to(r#"AssertionConsumerServiceIndex="7""#).unwrap(),
        "https://wiki.example.com/other"
    );
    assert_eq!(to(""), Ok(WIKI_AT.to_owned()));
    for other in [
        "https://evil.example.net/saml/acs",
        "https://wiki.example.com/saml/ACS",
        "https://WIKI.example.com/saml/acs",
        "HTTPS://wiki.example.com/saml/acs",
        "http://wiki.example.com/saml/acs",
        "https://wiki.example.com:443/saml/acs",
        "https://wiki.example.com/saml/acs/",
        "https://wiki.example.com/saml/acs?",
        "https://wiki.example.com/saml/acs?a=b",
        "https://wiki.example.com/saml/acs#a",
        "https://wiki.example.com/saml/%61cs",
        "https://wiki.example.com/saml/../saml/acs",
        "https://wiki.example.com/query?a=b&amp;c=d",
        "https://wiki.example.com/query",
        "https://wiki.example.com@evil.example.net/saml/acs",
        " https://wiki.example.com/saml/acs",
        "https://wiki.example.com/saml/acs\u{200b}",
        "//wiki.example.com/saml/acs",
        "javascript:alert(1)",
        "",
    ] {
        assert_eq!(named(other), Err(Refusal::NotRegistered), "{other}");
        assert_eq!(app.address(other).err(), Some(Refusal::NotRegistered));
    }
    let number = |sent| to(&format!(r#"AssertionConsumerServiceIndex="{sent}""#));
    assert_eq!(number("1"), Err(Refusal::NotRegistered));
    assert_eq!(number("65536"), Err(Refusal::Unreadable));
    let both =
        format!(r#"AssertionConsumerServiceURL="{WIKI_AT}" AssertionConsumerServiceIndex="0""#);
    assert_eq!(to(&both), Err(Refusal::Unreadable));
}

#[test]
fn a_request_from_another_app_or_for_another_place_is_refused() {
    let usual = |issuer: &str| request_of(USUAL, issuer);
    for issuer in [
        "",
        "<saml:Issuer/>",
        "<saml:Issuer> </saml:Issuer>",
        "<saml:Issuer>a b</saml:Issuer>",
        r#"<saml:Issuer Format="urn:oasis:names:tc:SAML:2.0:nameid-format:persistent">https://wiki.example.com/saml/metadata</saml:Issuer>"#,
        r#"<saml:Issuer NameQualifier="a">https://wiki.example.com/saml/metadata</saml:Issuer>"#,
        r#"<saml:Issuer SPNameQualifier="a">https://wiki.example.com/saml/metadata</saml:Issuer>"#,
        r#"<saml:Issuer SPProvidedID="a">https://wiki.example.com/saml/metadata</saml:Issuer>"#,
    ] {
        assert_eq!(why(&usual(issuer)), Some(Refusal::NoIssuer), "{issuer}");
    }
    let long = format!("<saml:Issuer>{}</saml:Issuer>", "a".repeat(1025));
    assert_eq!(why(&usual(&long)), Some(Refusal::NoIssuer));
    for issuer in [
        "https://wiki.example.com/saml/metadat",
        "https://wiki.example.com/saml/Metadata",
        "https://wiki.example.com/saml/metadata<!-- -->.evil.example",
        "https://wiki.example.com/saml/metadata<![CDATA[/x]]>",
        "https://wiki.example.com/saml/metadata&#47;",
    ] {
        let issuer = format!("<saml:Issuer>{issuer}</saml:Issuer>");
        assert_eq!(why(&usual(&issuer)), Some(Refusal::AnotherApp), "{issuer}");
    }
    let twice = format!("{FROM_WIKI}{FROM_WIKI}");
    assert_eq!(why(&usual(&twice)), Some(Refusal::Unreadable));
    let inside = "<saml:Issuer>https://wiki.example.com/saml/metadata<a/></saml:Issuer>";
    assert_eq!(why(&usual(inside)), Some(Refusal::Unreadable));

    let elsewhere = USUAL.replace("/saml/acme", "/saml/other");
    let elsewhere = request_of(&elsewhere, FROM_WIKI);
    assert_eq!(why(&elsewhere), Some(Refusal::ForAnotherAddress));
    let nowhere = r#"ID="_a1" Version="2.0" IssueInstant="2026-12-27T10:00:00Z""#;
    assert_eq!(why(&request_of(nowhere, FROM_WIKI)), None);
}

#[test]
fn an_old_request_and_one_from_the_future_are_refused() {
    let app = app(Requests::Unchecked);
    let query = query(&request(""));
    let on = |after: Duration| at(Sent::Redirect { query: &query }, &app, NOW + after).err();
    let moment = Duration::milliseconds(1);
    assert_eq!(on(REQUEST_COUNTS_FOR), None);
    assert_eq!(on(REQUEST_COUNTS_FOR + moment), Some(Refusal::TooOld));
    assert_eq!(on(-REQUEST_COUNTS_FOR), None);
    assert_eq!(on(-REQUEST_COUNTS_FOR - moment), Some(Refusal::NotYet));
    for (time, refusal) in [
        ("0001-01-01T00:00:00Z", Refusal::TooOld),
        ("2999-12-30T23:59:59Z", Refusal::NotYet),
        ("9999-12-31T23:59:59Z", Refusal::Unreadable),
        ("2026-12-27T10:00:00+01:00", Refusal::Unreadable),
        ("2026-12-27", Refusal::Unreadable),
        ("", Refusal::Unreadable),
    ] {
        let document = request("").replace("2026-12-27T10:00:00Z", time);
        assert_eq!(why(&document), Some(refusal), "{time}");
    }
}

#[test]
fn an_id_that_would_break_the_answer_is_refused() {
    let with = |id: &str| why(&request("").replace(r#"ID="_a1""#, &format!(r#"ID="{id}""#)));
    let longest = format!("_{}", "a".repeat(LONGEST_ID - 1));
    assert_eq!(with(&longest), None);
    assert_eq!(with("a-b.c_D9"), None);
    let too_long = format!("{longest}a");
    let very_long = "a".repeat(60_000);
    for bad in [
        "",
        " ",
        "1a",
        "-a",
        "a b",
        "a:b",
        "a&quot;b",
        "a&lt;b/&gt;",
        "a&#10;b",
        "é",
        "a\u{202e}",
        &too_long,
        &very_long,
    ] {
        assert_eq!(with(bad), Some(Refusal::UnfitId), "{bad:.40}");
    }
}

#[test]
fn a_request_for_what_hallkeep_does_not_do_is_refused() {
    let version = request("").replace("2.0\"", "1.1\"");
    assert_eq!(why(&version), Some(Refusal::AnotherVersion));
    let binding = |name| {
        let name = format!("urn:oasis:names:tc:SAML:2.0:bindings:{name}");
        why(&request(&format!(r#"ProtocolBinding="{name}""#)))
    };
    assert_eq!(binding("HTTP-POST"), None);
    assert_eq!(binding("HTTP-Artifact"), Some(Refusal::AnotherBinding));
    let someone = "<saml:Subject><saml:NameID>zoe@example.com</saml:NameID></saml:Subject>";
    let someone = request_of(USUAL, &format!("{FROM_WIKI}{someone}"));
    assert_eq!(why(&someone), Some(Refusal::AsksForSomeone));
}

#[test]
fn what_an_app_asks_for_beyond_an_answer_is_told_to_whoever_answers() {
    let app = app(Requests::Unchecked);
    let wants = |attributes: &str, elements: &str| {
        let elements = format!("{FROM_WIKI}{elements}");
        let query = query(&request_of(&format!("{USUAL} {attributes}"), &elements));
        taken(Sent::Redirect { query: &query }, &app).map(|request| request.wants)
    };
    assert_eq!(wants("", ""), Ok(Wants::default()));

    let mfa = "https://refeds.org/profile/mfa";
    let password = "urn:oasis:names:tc:SAML:2.0:ac:classes:PasswordProtectedTransport";
    let class =
        |name: &str| format!("<saml:AuthnContextClassRef>{name}</saml:AuthnContextClassRef>");
    let way = |attributes: &str, inside: &str| {
        let way = format!(
            "<samlp:RequestedAuthnContext {attributes}>{inside}</samlp:RequestedAuthnContext>"
        );
        wants("", &way).map(|wants| wants.way.unwrap())
    };
    for (said, comparison) in [
        ("", Comparison::Exact),
        (r#"Comparison="exact""#, Comparison::Exact),
        (r#"Comparison="minimum""#, Comparison::Minimum),
        (r#"Comparison="better""#, Comparison::Better),
        (r#"Comparison="maximum""#, Comparison::Maximum),
    ] {
        let both = format!("{}{}", class(&format!("\n {mfa} ")), class(password));
        let classes = vec![mfa.to_owned(), password.to_owned()];
        assert_eq!(
            way(said, &both),
            Ok(WantedWay {
                classes,
                comparison
            }),
            "{said}"
        );
    }
    // In the standard's other form no way can be met, and it is still told that one is asked for.
    let other = format!("<saml:AuthnContextDeclRef>{mfa}</saml:AuthnContextDeclRef>");
    assert_eq!(way("", &other).unwrap().classes, Vec::<String>::new());
    for bad in [
        way(r#"Comparison="any""#, &class(mfa)),
        way("", ""),
        way("", &class("")),
    ] {
        assert_eq!(bad, Err(Refusal::Unreadable));
    }

    let name = |attributes: &str| {
        let name = format!("<samlp:NameIDPolicy {attributes}/>");
        wants("", &name).unwrap().name
    };
    let named = |format, meant_for: Option<&str>| {
        let meant_for = meant_for.map(str::to_owned);
        Some(WantedName { format, meant_for })
    };
    let format = |name: &str| format!(r#"Format="urn:oasis:names:tc:SAML:{name}""#);
    for nothing in [
        "",
        r#"AllowCreate="true""#,
        &format("1.1:nameid-format:unspecified"),
        &format("2.0:nameid-format:unspecified"),
        &format!(r#"SPNameQualifier="{WIKI}""#),
    ] {
        assert_eq!(name(nothing), None, "{nothing}");
    }
    for (sent, own) in [
        ("1.1:nameid-format:emailAddress", NameFormat::Email),
        ("2.0:nameid-format:persistent", NameFormat::Persistent),
    ] {
        assert_eq!(name(&format(sent)), named(WantedFormat::One(own), None));
    }
    let transient = "urn:oasis:names:tc:SAML:2.0:nameid-format:transient";
    assert_eq!(
        name(&format!(r#"Format="{transient}""#)),
        named(WantedFormat::Another(transient.to_owned()), None)
    );
    assert_eq!(
        name(r#"SPNameQualifier="https://slack.com""#),
        named(WantedFormat::Any, Some("https://slack.com"))
    );

    let both = format!(
        r#"{} SPNameQualifier="{WIKI}""#,
        format("2.0:nameid-format:persistent")
    );
    let persistent = WantedFormat::One(NameFormat::Persistent);
    assert_eq!(name(&both), named(persistent, None));

    let limits = r#"<saml:Conditions NotOnOrAfter="2026-12-27T10:01:00Z"/>"#;
    let conditions = Wants {
        conditions: true,
        ..Wants::default()
    };
    assert_eq!(wants("", limits), Ok(conditions));
    let attributes = Wants {
        attributes: Some(3),
        ..Wants::default()
    };
    assert_eq!(
        wants(r#"AttributeConsumingServiceIndex="3""#, ""),
        Ok(attributes)
    );
    // The library says nothing of this one. When that changes, it is to be told too.
    let scoping = r#"<samlp:Scoping ProxyCount="0"/>"#;
    assert_eq!(wants("", scoping), Ok(Wants::default()));
}

#[test]
fn where_an_app_asks_to_be_answered_is_told_before_it_is_known() {
    let asked = |more: &str| {
        let query = query(&request(more));
        Asked::read(Sent::Redirect { query: &query }).map(|asked| asked.answer_at().clone())
    };
    assert_eq!(asked(""), Ok(AnswerAt::First));
    let elsewhere = "https://evil.example.net/?a=b#c";
    assert_eq!(
        asked(&format!(r#"AssertionConsumerServiceURL="{elsewhere}""#)),
        Ok(AnswerAt::Address(elsewhere.to_owned()))
    );
    assert_eq!(
        asked(r#"AssertionConsumerServiceIndex="7""#),
        Ok(AnswerAt::Number(7))
    );
    // What a log and an admin see of it.
    let hostile = "https://evil.example.net/&#10;&lt;script&gt;\u{202e}";
    let long = format!("{hostile}{}", "a".repeat(40_000));
    for (sent, shown) in [
        (hostile, "https://evil.example.net/%0A%3Cscript%3E%E2%80%AE"),
        (&long, " (cut)"),
    ] {
        let at = asked(&format!(r#"AssertionConsumerServiceURL="{sent}""#)).unwrap();
        let (to_people, to_us) = (at.to_string(), format!("{at:?}"));
        assert!(
            to_people.ends_with(shown) && to_people.len() < 400,
            "{to_people}"
        );
        assert_eq!(to_people, to_us);
    }
    assert_eq!(AnswerAt::Number(7).to_string(), "its address number 7");
    assert_eq!(AnswerAt::First.to_string(), "its first address");
    // Asking for it is not enough.
    let app = app(Requests::Unchecked);
    for other in [AnswerAt::Address(elsewhere.to_owned()), AnswerAt::Number(1)] {
        assert_eq!(app.answer_at(&other).err(), Some(Refusal::NotRegistered));
    }
}

#[test]
fn what_an_app_wants_back_is_not_printed() {
    let app = app(Requests::Unchecked);
    let query = format!("{}&RelayState=hidden", query(&request("")));
    let form = form(&request(""));
    let post = Sent::Post {
        request: &form,
        relay_state: Some("hidden"),
    };
    for sent in [Sent::Redirect { query: &query }, post] {
        let shown = format!("{sent:?} {:?}", Asked::read(sent).unwrap());
        assert!(shown.contains(WIKI), "{shown}");
        assert!(shown.starts_with("Redirect(..)") || shown.starts_with("Post(..)"));
        let request = taken(sent, &app).unwrap();
        assert_eq!(request.relay_state.as_deref(), Some("hidden"));
        let shown = format!("{shown} {request:?}");
        assert!(shown.contains("_a1") && shown.contains(WIKI_AT), "{shown}");
        assert!(!shown.contains("hidden"), "{shown}");
        assert!(!shown.contains(&form) && !shown.contains(&query), "{shown}");
    }
    let name = format!(r#"<samlp:NameIDPolicy Format="{}"/>"#, "a".repeat(40_000));
    let long = common::query(&request_of(USUAL, &format!("{FROM_WIKI}{name}")));
    let request = taken(Sent::Redirect { query: &long }, &app).unwrap();
    let shown = format!("{request:?}");
    assert!(shown.contains("Wants(") && shown.contains("aaa (cut)"));
    assert!(shown.len() < 1000);
}

#[test]
fn only_a_request_with_the_apps_own_signature_is_taken_from_one_that_signs() {
    let app = signed_by(&OTHER.certificate);
    let plain = format!("{}&RelayState=there", query(&request("")));
    let good = signed(&plain, &OTHER, RSA_SHA256);
    let request = taken(Sent::Redirect { query: &good }, &app).unwrap();
    assert!(request.proven);
    assert_eq!(request.relay_state.as_deref(), Some("there"));
    // It is over the letters as they were sent, also where another writer would escape in small ones.
    let small = signed(
        &plain.replace("%2B", "%2b").replace("%3D", "%3d"),
        &OTHER,
        RSA_SHA256,
    );
    assert_eq!(why_query(&small, &app), None);
    // Any of several, for an app that changes its own.
    let both = Requests::Signed(vec![KEY.certificate.clone(), OTHER.certificate.clone()]);
    assert_eq!(why_query(&good, &common::app(both)), None);

    let (unsigned, signature) = good.split_once("&SigAlg=").unwrap();
    let (algorithm, signature) = signature.split_once("&Signature=").unwrap();
    let other = query(&common::request(r#"ForceAuthn="true""#));
    let wrong = Some(Refusal::WrongSignature);
    for (sent, refusal) in [
        (plain.clone(), Some(Refusal::NotSigned)),
        (good.replace("there", "elsewhere"), wrong),
        (good.replace("&RelayState=there", ""), wrong),
        (
            good.replace(unsigned, &format!("{other}&RelayState=there")),
            wrong,
        ),
        (signed(&plain, &KEY, RSA_SHA256), wrong),
        (format!("{unsigned}&SigAlg={algorithm}"), wrong),
        (format!("{unsigned}&Signature={signature}"), wrong),
        (format!("{unsigned}&SigAlg={algorithm}&Signature="), wrong),
        (
            format!("{unsigned}&SigAlg={algorithm}&Signature=AAAA"),
            wrong,
        ),
        (
            signed(&plain, &OTHER, "http://www.w3.org/2000/09/xmldsig#rsa-sha1"),
            Some(Refusal::UnfitSignature),
        ),
        (
            signed(
                &plain,
                &OTHER,
                "http://www.w3.org/2000/09/xmldsig#hmac-sha1",
            ),
            Some(Refusal::UnfitSignature),
        ),
        (
            signed(
                &plain,
                &OTHER,
                "http://www.w3.org/2001/04/xmldsig-more#ecdsa-sha256",
            ),
            Some(Refusal::UnfitSignature),
        ),
        (
            format!("{good}&RelayState=there"),
            Some(Refusal::Unreadable),
        ),
        (format!("{plain}&{good}"), Some(Refusal::Unreadable)),
        (
            good.replace("SigAlg", "%53igAlg"),
            Some(Refusal::Unreadable),
        ),
    ] {
        assert_eq!(why_query(&sent, &app), refusal, "{sent}");
    }
    // One that is signed has to say whom it is for.
    let nowhere = r#"ID="_a1" Version="2.0" IssueInstant="2026-12-27T10:00:00Z""#;
    let nowhere = signed(&query(&request_of(nowhere, FROM_WIKI)), &OTHER, RSA_SHA256);
    assert_eq!(why_query(&nowhere, &app), Some(Refusal::ForAnotherAddress));
}

const INSIDE: &str = r##"<ds:Signature xmlns:ds="http://www.w3.org/2000/09/xmldsig#"><ds:SignedInfo><ds:CanonicalizationMethod Algorithm="http://www.w3.org/2001/10/xml-exc-c14n#"/><ds:SignatureMethod Algorithm="http://www.w3.org/2001/04/xmldsig-more#rsa-sha256"/><ds:Reference URI="#_a1"><ds:Transforms><ds:Transform Algorithm="http://www.w3.org/2000/09/xmldsig#enveloped-signature"/><ds:Transform Algorithm="http://www.w3.org/2001/10/xml-exc-c14n#"/></ds:Transforms><ds:DigestMethod Algorithm="http://www.w3.org/2001/04/xmlenc#sha256"/><ds:DigestValue>AAAA</ds:DigestValue></ds:Reference></ds:SignedInfo><ds:SignatureValue>AAAA</ds:SignatureValue></ds:Signature>"##;

#[test]
fn a_signature_that_nobody_can_check_proves_nothing() {
    // No certificate was given, so any signature is as good as none.
    let open = app(Requests::Unchecked);
    let good = signed(&query(&request("")), &KEY, RSA_SHA256);
    for sent in [good.clone(), good.replace("SigAlg=http", "SigAlg=nothing")] {
        let request = taken(Sent::Redirect { query: &sent }, &open).unwrap();
        assert!(!request.proven);
        assert_eq!(request.to.address(), WIKI_AT);
    }
    let elsewhere = request(r#"AssertionConsumerServiceURL="https://evil.example.net/""#);
    let elsewhere = signed(&query(&elsewhere), &KEY, RSA_SHA256);
    assert_eq!(why_query(&elsewhere, &open), Some(Refusal::NotRegistered));

    // One inside the document is not checked, so an app that has to sign cannot come with one.
    let inside = form(&request_of(USUAL, &format!("{FROM_WIKI}{INSIDE}")));
    let sent = Sent::Post {
        request: &inside,
        relay_state: None,
    };
    assert!(!taken(sent, &open).unwrap().proven);
    let signs = signed_by(&OTHER.certificate);
    assert_eq!(taken(sent, &signs).err(), Some(Refusal::SignedInside));
    let plain = form(&request(""));
    let sent = Sent::Post {
        request: &plain,
        relay_state: None,
    };
    assert_eq!(taken(sent, &signs).err(), Some(Refusal::NotSigned));
}

#[test]
fn what_is_no_request_is_refused() {
    let usual = request("");
    let doctype = |inside: &str| format!("<!DOCTYPE a{inside}>{usual}");
    let laughs = r#" [<!ENTITY a "aaaa"><!ENTITY b "&a;&a;&a;&a;">]"#;
    for bad in [
        doctype(""),
        doctype(laughs),
        doctype(r#" [<!ENTITY a SYSTEM "file:///etc/passwd">]"#),
        doctype(r#" SYSTEM "https://evil.example.net/a.dtd""#),
    ] {
        assert_eq!(why(&bad), Some(Refusal::Doctype), "{bad}");
    }
    let id_twice = usual.replace(r#"ID="_a1""#, r#"ID="_a1" ID="_a2""#);
    let nested = |deep: usize| {
        let (open, close) = ("<a>".repeat(deep), "</a>".repeat(deep));
        request_of(USUAL, &format!("{FROM_WIKI}{open}{close}"))
    };
    for bad in [
        String::new(),
        " ".to_owned(),
        "a".to_owned(),
        "<a/>".to_owned(),
        usual.replace("AuthnRequest", "Response"),
        usual.replace("SAML:2.0:protocol", "SAML:1.1:protocol"),
        usual.replace("samlp:AuthnRequest", "AuthnRequest"),
        usual.replace("</samlp:AuthnRequest>", ""),
        format!("{usual}{usual}"),
        format!("{usual}a"),
        usual.replace("metadata<", "metadata&a;<"),
        usual.replace("metadata<", "metadata&#0;<"),
        usual.replace("metadata<", "metadata\u{1}<"),
        id_twice,
        nested(200),
        nested(5_000),
    ] {
        assert_eq!(why(&bad), Some(Refusal::Unreadable), "{bad:.300}");
    }
    let app = app(Requests::Unchecked);
    let good = query(&usual);
    let cut: String = good.chars().take(good.len() / 2).collect();
    let mut trailing = packed(usual.as_bytes());
    trailing.push(0);
    let utf_16: Vec<u8> = usual.encode_utf16().flat_map(u16::to_le_bytes).collect();
    for bad in [
        String::new(),
        "SAMLRequest".to_owned(),
        "SAMLRequest=".to_owned(),
        "SAMLRequest=%".to_owned(),
        "SAMLRequest=*".to_owned(),
        cut,
        query_of(usual.as_bytes()),
        query_of(&trailing),
        query_of(&packed(&utf_16)),
        query_of(&packed(b"\xff\xfe")),
        format!("{good}&{good}"),
        format!("{good}&SAMLResponse=a"),
        good.replace("SAMLRequest", "samlrequest"),
        good.replace("SAMLRequest", "%53AMLRequest"),
        format!("{good}&SAMLEncoding=urn:other"),
        format!("{good}&RelayState=%"),
        format!("{good}&RelayState=%FF"),
        format!("{good}&RelayState=a%00b"),
        format!("{good}\n"),
        format!("?{good}"),
        format!("{good}#a"),
    ] {
        assert_eq!(
            why_query(&bad, &app),
            Some(Refusal::Unreadable),
            "{bad:.60}"
        );
    }
    for bad in ["", "*", "PA==PA==", "/w==", "🙂"] {
        let sent = Sent::Post {
            request: bad,
            relay_state: None,
        };
        assert_eq!(taken(sent, &app).err(), Some(Refusal::Unreadable), "{bad}");
    }
}

#[test]
fn nothing_long_is_read() {
    let app = app(Requests::Unchecked);
    let good = query(&request(""));
    let with = |length: usize| format!("{good}&RelayState={}", "a".repeat(length));
    assert_eq!(why_query(&with(LONGEST_RELAY_STATE), &app), None);
    let too_long = Some(Refusal::RelayStateTooLong);
    assert_eq!(why_query(&with(LONGEST_RELAY_STATE + 1), &app), too_long);
    let all = LONGEST_REQUEST - with(0).len();
    assert_eq!(why_query(&with(all), &app), too_long);
    assert_eq!(why_query(&with(all + 1), &app), Some(Refusal::TooLong));
    let usual = form(&request(""));
    let relay_state = "a".repeat(LONGEST_RELAY_STATE + 1);
    let sent = Sent::Post {
        request: &usual,
        relay_state: Some(&relay_state),
    };
    assert_eq!(taken(sent, &app).err(), too_long);

    // Small on the way, and large when it is unpacked.
    let filled = |spaces: usize| format!("{}{}", request(""), " ".repeat(spaces));
    let fits = LONGEST_REQUEST - request("").len();
    assert_eq!(why(&filled(fits)), None);
    for large in [fits + 1, 32 * 1024 * 1024] {
        assert_eq!(
            why_query(&query(&filled(large)), &app),
            Some(Refusal::TooLong)
        );
    }
    for large in [fits + 1, LONGEST_REQUEST * 2, 32 * 1024 * 1024] {
        let form = form(&filled(large));
        let sent = Sent::Post {
            request: &form,
            relay_state: None,
        };
        assert_eq!(taken(sent, &app).err(), Some(Refusal::TooLong));
    }
}

#[test]
fn no_refusal_repeats_what_was_sent() {
    let marked = request("").replace("wiki", "marked");
    let query = signed(&query(&marked), &OTHER, "marked");
    let asked = Asked::read(Sent::Redirect { query: &query }).unwrap();
    let why = asked.of(&app(Requests::Unchecked), AT, NOW).unwrap_err();
    assert!(!format!("{why} {why:?}").contains("marked"));
}
