//! The page that brings an answer to an app that uses SAML, and what somebody is told when there is none
//! (ticket 32d). Whoever sends people to such apps has it drawn here, so that it looks like the rest.

use askama::Template;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use hallkeep_core::{Look, OfApp};

use crate::assets;
use crate::pages::Line;
use crate::pages::show;
use crate::problem::{Problem, Told, protect};

/// The page's own policy, for an app at `https` and for one that was registered without it. It is the usual one
/// but for `form-action`, which has the scheme alone: Chromium holds it against wherever the app leads on to as
/// well, and many lead on to another host (ADR 0008). In its place, there is one form on the page, to
/// the one address that the app registered, and everything in it is escaped (refusal R49).
const POLICIES: [(&str, HeaderValue); 2] = [
    (
        "https://",
        HeaderValue::from_static(
            "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self'; connect-src 'self'; form-action https:; base-uri 'none'; frame-ancestors 'none'",
        ),
    ),
    (
        "http://",
        HeaderValue::from_static(
            "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self'; connect-src 'self'; form-action http: https:; base-uri 'none'; frame-ancestors 'none'",
        ),
    ),
];

#[derive(Template)]
#[template(path = "answer.html")]
pub struct AnswerPage {
    pub assets: &'static str,
    pub line: Line,
    pub look: Look,
    /// The app's title.
    pub app: String,
    /// Where the app takes answers.
    pub address: String,
    /// Each with its name. Whoever sends the first is signed in at the app.
    pub fields: Vec<(&'static str, String)>,
}

impl AnswerPage {
    /// `of` says whose the app is and how it looks, and `issuer` is this server's address.
    pub fn answer(
        issuer: &str,
        app: String,
        of: Option<OfApp>,
        address: String,
        fields: Vec<(&'static str, String)>,
    ) -> Response {
        let (line, look) = Line::and_look(issuer, &app, of);
        let begins = |scheme: &str| {
            let sent = address.as_bytes().get(..scheme.len());
            sent.is_some_and(|sent| sent.eq_ignore_ascii_case(scheme.as_bytes()))
        };
        let policy = POLICIES.into_iter().find(|(scheme, _)| begins(scheme));
        let page = policy.ok_or_else(|| Problem::failed("an app has an address that is none"));
        let page = page.and_then(|(_, policy)| {
            let mut page = show(&Self {
                assets: assets::version(),
                line,
                look,
                app,
                address,
                fields,
            })?;
            let headers = page.headers_mut();
            headers.insert(header::CONTENT_SECURITY_POLICY, policy);
            protect(headers);
            Ok(page)
        });
        page.unwrap_or_else(|problem: Problem| problem.answer(&HeaderMap::new()))
    }
}

static REQUEST_REFUSED: Told = Told {
    status: StatusCode::BAD_REQUEST,
    code: "app_request_refused",
    title: "Hallkeep could not take what the app sent",
    detail: "Nothing is wrong with your sign-in, and there is nothing for you to change. Whoever looks after the app can put it right: by the number on this page, an admin finds what was wrong.",
};

/// Which of several apps it was is not known.
static ADDRESS_UNKNOWN: Told = Told {
    status: StatusCode::BAD_REQUEST,
    code: "app_address_unknown",
    title: "This app cannot sign you in yet",
    detail: "It asked Hallkeep to send you to an address that is not set up for it, so Hallkeep stopped here. Nothing is wrong with your sign-in. Whoever looks after the app can put it right.",
};

/// Which of the two is missing is not said: the page of their apps shows them both.
static ADDRESS_NEEDED: Told = Told {
    status: StatusCode::FORBIDDEN,
    code: "app_needs_address",
    title: "This app needs to know your email address",
    detail: "It knows people by their address, so it cannot open without yours. It is told the address that your organization shows of you, once you have shown that it is yours and said so. The page of your apps has a button for that. Then open the app again.",
};

static KNOWS_SOMEONE_ELSE: Told = Told {
    status: StatusCode::FORBIDDEN,
    code: "app_knows_someone_else",
    title: "This app may take you for someone else",
    detail: "What it would call you was somebody else's there. So that nobody opens what is another person's, an admin of your organization has to say first that it is yours now. Give them the number on this page.",
};

static TOO_MUCH_TO_SAY: Told = Told {
    status: StatusCode::FORBIDDEN,
    code: "app_told_too_much",
    title: "This app cannot take all that it is told of you",
    detail: "You are in so many groups that it would be more than an app takes. An admin of your organization can have the app told of fewer. Give them the number on this page.",
};

static MANY_SIGN_IN: Told = Told {
    status: StatusCode::SERVICE_UNAVAILABLE,
    code: "many_sign_in",
    title: "Many people are signing in at this moment",
    detail: "So the app was not opened for you yet. Nothing is wrong with your sign-in. Open the app again in a moment.",
};

impl Problem {
    fn told_as(told: &'static Told, reference: impl Into<Option<String>>) -> Self {
        Self::Told {
            told,
            reference: reference.into(),
        }
    }

    /// What an app sent does not read, or does not hold against the app.
    pub fn app_request_refused(reference: String) -> Self {
        Self::told_as(&REQUEST_REFUSED, reference)
    }

    /// As [`Problem::AppAddress`], of an app that is not known.
    pub fn some_app_address(reference: String) -> Self {
        Self::told_as(&ADDRESS_UNKNOWN, reference)
    }

    pub fn app_needs_address() -> Self {
        Self::told_as(&ADDRESS_NEEDED, None)
    }

    pub fn app_knows_someone_else(reference: String) -> Self {
        Self::told_as(&KNOWS_SOMEONE_ELSE, reference)
    }

    pub fn many_sign_in() -> Self {
        Self::told_as(&MANY_SIGN_IN, None)
    }

    pub fn app_told_too_much(reference: String) -> Self {
        Self::told_as(&TOO_MUCH_TO_SAY, reference)
    }
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;

    use super::*;
    use crate::pages::ChoosePage;

    async fn page(address: &str, state: &str) -> (HeaderMap, String) {
        let fields = vec![
            ("SAMLResponse", "PHNhbWw+".to_owned()),
            ("RelayState", state.to_owned()),
        ];
        let app = "\"><b>Wiki</b>".to_owned();
        let issuer = "https://login.example.com";
        let page = AnswerPage::answer(issuer, app, None, address.to_owned(), fields);
        let headers = page.headers().clone();
        let page = to_bytes(page.into_body(), usize::MAX).await.unwrap();
        (headers, String::from_utf8(page.to_vec()).unwrap())
    }

    /// Refusal R49.
    #[tokio::test]
    async fn an_answer_goes_to_one_address_and_nothing_gets_out_of_its_field() {
        let breaks_out =
            "\"></form><form action=https://evil.example.com><input name='a' value=\"&";
        let address = "https://wiki.example.com/saml?a=\"'><script>";
        let (headers, page) = page(address, breaks_out).await;
        assert_eq!(page.matches("<form").count(), 1);
        assert_eq!(page.matches("<script").count(), 1);
        assert_eq!(page.matches("<input").count(), 2);
        assert!(!page.contains("<b>Wiki"), "{page}");
        let policy = headers["content-security-policy"].to_str().unwrap();
        assert!(policy.contains("form-action https:;"), "{policy}");
        assert!(policy.contains("frame-ancestors 'none'"));
        assert_eq!(headers["x-frame-options"], "DENY");
        assert_eq!(headers["cache-control"], "no-store");
    }

    /// Refusal R59. These pages are drawn for a protocol, and take the app's look as the others do: the
    /// colour, and the links outside the side of the answer, which ends before them.
    #[tokio::test]
    async fn a_page_of_a_protocol_has_no_link_of_a_look_on_its_answer_side() {
        let of = OfApp {
            owner: "Northwind Dental".to_owned(),
            look: Look {
                colour: Some("#1a7f64".to_owned()),
                terms_address: Some("https://terms.example.org/".to_owned()),
                ..Look::default()
            },
        };
        let issuer = "https://login.example.com";
        let app = "Wiki".to_owned();
        let address = "https://wiki.example.com/saml".to_owned();
        let answer = AnswerPage::answer(issuer, app.clone(), Some(of.clone()), address, Vec::new());
        let choices = vec![("Southwind".to_owned(), "/on".to_owned())];
        let choose = ChoosePage::answer(issuer, app, Some(of), choices);
        for page in [answer, choose] {
            let page = to_bytes(page.into_body(), usize::MAX).await.unwrap();
            let page = String::from_utf8(page.to_vec()).unwrap();
            let (question, answered) = page.split_once("<div class=\"answer").unwrap();
            let (answered, links) = answered.split_once("<p class=\"small links\">").unwrap();
            let [opened, closed] = ["<div", "</div"].map(|tag| answered.matches(tag).count());
            assert_eq!(closed, opened + 1, "{answered}");
            assert!(question.contains("/look/1a7f64.css"), "{question}");
            assert!(
                links.contains("href=\"https://terms.example.org/\""),
                "{links}"
            );
            assert!(
                links.contains("Terms<span class=\"unseen\"> of Northwind Dental</span>"),
                "{links}"
            );
            assert!(!answered.contains("terms.example.org"), "{answered}");
        }
    }

    /// The page differs from all others in where its form may lead, and in nothing else.
    #[tokio::test]
    async fn it_is_as_well_held_as_any_other_page() {
        let mut usual = HeaderMap::new();
        protect(&mut usual);
        for (address, action) in [
            ("https://wiki.example.com/saml", "https:"),
            ("HTTPS://wiki.example.com/saml", "https:"),
            ("http://wiki.example.com/saml", "http: https:"),
        ] {
            let (headers, _) = page(address, "").await;
            for (name, value) in &usual {
                let is = headers[name].to_str().unwrap();
                let is = is.replace(&format!("form-action {action};"), "form-action 'self';");
                assert_eq!(is, value.to_str().unwrap(), "{name}");
            }
        }
        let (headers, page) = page("javascript:alert(1)", "").await;
        assert!(!page.contains("<form"));
        assert_eq!(
            headers["content-security-policy"],
            usual["content-security-policy"]
        );
    }
}
