//! What a proxy says of a request that it asks about.
//!
//! Every one of these headers can also be sent by a visitor. It counts because the proxy writes it
//! anew each time, and because nothing here is believed before the proxy has shown that it is one of
//! the app's. A header that is there twice says that the visitor's is still beside the proxy's, and
//! then nothing is known of what was asked for (refusal R15).

use axum::http::{HeaderMap, HeaderName, Method, Uri, header};
use hallkeep_core::OWN_PATH;
use hallkeep_keys::{TokenHash, TokenKind};

/// The header in which a proxy shows its key.
pub const PROXY_KEY: &str = "hallkeep-proxy-key";

/// How proxies ask. Each has an address of its own here, so that only the headers are read which that
/// proxy writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// `auth_request`, which takes no answer to the visitor but 401 and 403.
    Nginx,
    /// `forward_auth` of Caddy and `forwardAuth` of Traefik, which say the same in the same headers.
    Forwarded,
    /// `ext_authz` over HTTP. The question is the request itself, without its body, under a path of
    /// ours.
    Envoy,
}

/// What someone asked an app for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// As a front check has it: in small letters, and with its port when that is not the usual one.
    pub host: String,
    /// The path with what follows it, exactly as it was sent. Nothing is decided by it.
    pub target: String,
    /// Whether it is a person who opens a page, and can be sent to sign in. Not so for a script that
    /// asks for JSON, a picture in a page, a WebSocket, or a form that is sent.
    pub opens_a_page: bool,
}

/// The proxy did not say what was asked for, or said it in a way that can be read as two things.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unclear(pub &'static str);

/// The value of a header that is there once, in letters that everyone reads alike.
fn once<'h>(headers: &'h HeaderMap, name: &'static str) -> Result<Option<&'h str>, Unclear> {
    let mut sent = headers.get_all(name).into_iter();
    let Some(value) = sent.next() else {
        return Ok(None);
    };
    if sent.next().is_some() {
        return Err(Unclear(name));
    }
    value.to_str().map(Some).map_err(|_| Unclear(name))
}

fn need<'h>(headers: &'h HeaderMap, name: &'static str) -> Result<&'h str, Unclear> {
    once(headers, name)?
        .filter(|value| !value.is_empty())
        .ok_or(Unclear(name))
}

/// A host as front checks have it, or nothing for what no front check can have. `scheme` says which
/// port goes without saying.
fn host_in(sent: &str, scheme: &str) -> Option<String> {
    let host = sent.to_ascii_lowercase();
    let usual = match scheme {
        "https" => ":443",
        "http" => ":80",
        _ => return None,
    };
    let host = host.strip_suffix(usual).unwrap_or(&host);
    let fits = |byte: u8| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b':');
    (!host.is_empty() && host.len() <= 259 && host.bytes().all(fits)).then(|| host.to_owned())
}

/// Whether this can be the path of a request, in letters that a browser sends.
pub fn is_target(sent: &str) -> bool {
    sent.starts_with('/') && sent.bytes().all(|byte| byte.is_ascii_graphic())
}

impl Question {
    /// `uri` and `method` are those of the question itself, and `under` is the path that Envoy puts
    /// before that of the visitor.
    pub fn read(
        way: Way,
        method: &Method,
        uri: &Uri,
        headers: &HeaderMap,
        under: &str,
    ) -> Result<Self, Unclear> {
        const METHOD: &str = "the method";
        let (method, scheme, host, target) = match way {
            Way::Nginx => {
                const URL: &str = "x-original-url";
                let url = need(headers, URL)?;
                let (scheme, rest) = url.split_once("://").ok_or(Unclear(URL))?;
                let end = rest.find('/').ok_or(Unclear(URL))?;
                let (host, target) = rest.split_at_checked(end).ok_or(Unclear(URL))?;
                let method = need(headers, "x-original-method")?;
                (method, scheme, (host, URL), target)
            }
            Way::Forwarded => {
                const HOST: &str = "x-forwarded-host";
                (
                    need(headers, "x-forwarded-method")?,
                    need(headers, "x-forwarded-proto")?,
                    (need(headers, HOST)?, HOST),
                    need(headers, "x-forwarded-uri")?,
                )
            }
            Way::Envoy => {
                let whole = uri.path_and_query().map_or("", |whole| whole.as_str());
                let target = whole.strip_prefix(under).ok_or(Unclear("the path"))?;
                (
                    method.as_str(),
                    need(headers, "x-forwarded-proto")?,
                    (need(headers, "host")?, "host"),
                    target,
                )
            }
        };
        let (host, said_in) = host;
        let host = host_in(host, scheme).ok_or(Unclear(said_in))?;
        if !is_target(target) {
            return Err(Unclear("the path"));
        }
        let method = Method::from_bytes(method.as_bytes()).map_err(|_| Unclear(METHOD))?;
        Ok(Self {
            host,
            target: target.to_owned(),
            opens_a_page: opens_a_page(&method, headers),
        })
    }

    /// Whether it is for one of our own pages on the app's host, which the proxy ought to send here and
    /// not ask about.
    pub fn is_for_us(&self) -> bool {
        self.target.starts_with(OWN_PATH)
    }
}

/// The host of the app on which one of our own pages was opened. Every proxy says it in the same
/// header.
pub fn host_of_own_page(headers: &HeaderMap) -> Result<String, Unclear> {
    const HOST: &str = "x-forwarded-host";
    let scheme = need(headers, "x-forwarded-proto")?;
    host_in(need(headers, HOST)?, scheme).ok_or(Unclear(HOST))
}

fn opens_a_page(method: &Method, headers: &HeaderMap) -> bool {
    let says = |name: HeaderName, what: &str| {
        let mut sent = headers.get_all(name).into_iter();
        sent.any(|value| value.to_str().is_ok_and(|value| value.contains(what)))
    };
    // Whatever is there says it. A browser that does not say it is passed over.
    let only = |name: &'static str, allowed: &[&str]| {
        let mut sent = headers.get_all(name).into_iter();
        sent.all(|value| value.to_str().is_ok_and(|value| allowed.contains(&value)))
    };
    matches!(*method, Method::GET | Method::HEAD)
        && says(header::ACCEPT, "text/html")
        && only("sec-fetch-mode", &["navigate"])
        && !headers.contains_key("x-requested-with")
        && !headers.contains_key(header::UPGRADE)
}

/// The hash of the key that the proxy shows. None also for one that is there twice or is no such key.
pub fn key_shown(headers: &HeaderMap) -> Option<TokenHash> {
    let shown = once(headers, PROXY_KEY).ok()??;
    TokenHash::of_presented(TokenKind::ProxyKey, shown).ok()
}

/// Whether a header is there with a name that only we use. An app that gets headers as variables reads
/// `_` in a name as `-`, and some read every mark so, so all of those are ours.
pub fn has_sent_ours(headers: &HeaderMap) -> bool {
    headers.keys().any(|name| {
        let after = name.as_str().strip_prefix("hallkeep");
        let marked = after.and_then(|after| after.bytes().next());
        name != PROXY_KEY && marked.is_some_and(|mark| !mark.is_ascii_alphanumeric())
    })
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    fn headers(sent: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in sent {
            headers.append(*name, HeaderValue::from_static(value));
        }
        headers
    }

    const UNDER: &str = "/front-check/envoy";

    fn read(
        way: Way,
        uri: &str,
        sent: &[(&'static str, &'static str)],
    ) -> Result<Question, Unclear> {
        let uri = uri.parse().unwrap();
        Question::read(way, &Method::GET, &uri, &headers(sent), UNDER)
    }

    fn at(host: &str, target: &str) -> Question {
        Question {
            host: host.to_owned(),
            target: target.to_owned(),
            opens_a_page: false,
        }
    }

    #[test]
    fn each_proxy_says_what_was_asked_for_in_its_own_way() {
        let asked = at("wiki.example.com", "/a%2Fb/../c?d=//e");
        let nginx = [
            ("x-original-method", "GET"),
            (
                "x-original-url",
                "https://wiki.example.com/a%2Fb/../c?d=//e",
            ),
        ];
        assert_eq!(read(Way::Nginx, "/", &nginx), Ok(asked.clone()));
        let forwarded = [
            ("x-forwarded-method", "GET"),
            ("x-forwarded-proto", "https"),
            ("x-forwarded-host", "Wiki.Example.com:443"),
            ("x-forwarded-uri", "/a%2Fb/../c?d=//e"),
        ];
        assert_eq!(read(Way::Forwarded, "/", &forwarded), Ok(asked.clone()));
        let envoy = [("host", "wiki.example.com"), ("x-forwarded-proto", "https")];
        let path = "/front-check/envoy/a%2Fb/../c?d=//e";
        assert_eq!(read(Way::Envoy, path, &envoy), Ok(asked));
    }

    #[test]
    fn a_port_goes_without_saying_only_where_it_is_the_usual_one() {
        for (scheme, sent, host) in [
            ("https", "wiki.example.com:443", Some("wiki.example.com")),
            ("https", "wiki.example.com:80", Some("wiki.example.com:80")),
            ("http", "wiki.localhost:80", Some("wiki.localhost")),
            ("http", "wiki.localhost:443", Some("wiki.localhost:443")),
            ("ws", "wiki.localhost:80", None),
        ] {
            assert_eq!(host_in(sent, scheme).as_deref(), host, "{scheme}://{sent}");
        }
        assert!(host_in(&"a".repeat(259), "https").is_some());
        assert_eq!(host_in(&"a".repeat(260), "https"), None);
    }

    /// Refusal R15.
    #[test]
    fn what_can_be_read_as_two_things_is_not_read() {
        let good = [
            ("x-forwarded-method", "GET"),
            ("x-forwarded-proto", "https"),
            ("x-forwarded-host", "wiki.example.com"),
            ("x-forwarded-uri", "/"),
        ];
        assert!(read(Way::Forwarded, "/", &good).is_ok());
        for (at, (name, value)) in good.into_iter().enumerate() {
            let mut without = good.to_vec();
            without.remove(at);
            assert_eq!(read(Way::Forwarded, "/", &without), Err(Unclear(name)));
            let mut empty = without.clone();
            empty.push((name, ""));
            assert!(read(Way::Forwarded, "/", &empty).is_err(), "{name}");
            // Even when both say the same.
            let twice = [&good[..], &[(name, value)]].concat();
            assert_eq!(read(Way::Forwarded, "/", &twice), Err(Unclear(name)));
        }
        for (name, bad) in [
            ("x-forwarded-proto", "wss"),
            ("x-forwarded-proto", "https, http"),
            ("x-forwarded-host", "wiki.example.com, notes.example.com"),
            ("x-forwarded-host", "wiki.example.com/notes"),
            ("x-forwarded-host", "robin@wiki.example.com"),
            ("x-forwarded-host", "wiki.example.com?"),
            ("x-forwarded-host", "[::1]"),
            ("x-forwarded-host", ":443"),
            ("x-forwarded-uri", "https://wiki.example.com/"),
            ("x-forwarded-uri", "*"),
            ("x-forwarded-uri", "/a b"),
            ("x-forwarded-method", "GE T"),
        ] {
            let mut sent = good.to_vec();
            sent.retain(|(other, _)| *other != name);
            sent.push((name, bad));
            assert!(read(Way::Forwarded, "/", &sent).is_err(), "{name}: {bad}");
        }
        for url in [
            "wiki.example.com/",
            "https://wiki.example.com",
            "https://robin@wiki.example.com/",
            "ftp://wiki.example.com/",
            "https:///",
            "",
        ] {
            let sent = [("x-original-method", "GET"), ("x-original-url", url)];
            assert!(read(Way::Nginx, "/", &sent).is_err(), "{url}");
        }
        let envoy = [("host", "wiki.example.com"), ("x-forwarded-proto", "https")];
        for path in ["/front-check/envoy", "/front-check/envoyage", "/other"] {
            assert!(read(Way::Envoy, path, &envoy).is_err(), "{path}");
        }
    }

    #[test]
    fn only_a_page_that_someone_opens_is_worth_a_sign_in() {
        let page = ("accept", "text/html,application/xhtml+xml,*/*;q=0.8");
        let opens = |method: Method, sent: &[(&'static str, &'static str)]| {
            opens_a_page(&method, &headers(sent))
        };
        assert!(opens(Method::GET, &[page]));
        assert!(opens(Method::HEAD, &[page]));
        assert!(opens(Method::GET, &[page, ("sec-fetch-mode", "navigate")]));
        for (method, sent) in [
            (Method::GET, &[][..]),
            (Method::GET, &[("accept", "application/json")]),
            (Method::GET, &[("accept", "*/*")]),
            (Method::POST, &[page]),
            (Method::GET, &[page, ("sec-fetch-mode", "cors")]),
            (Method::GET, &[page, ("x-requested-with", "XMLHttpRequest")]),
            (Method::GET, &[page, ("upgrade", "websocket")]),
        ] {
            assert!(!opens(method, sent), "{sent:?}");
        }
    }

    /// Refusal R15.
    #[test]
    fn a_header_of_ours_is_known_however_it_is_written() {
        for ours in [
            "hallkeep-person",
            "hallkeep_person",
            "hallkeep_proxy_key",
            "hallkeep-proxy_key",
            "hallkeep.person",
            "hallkeep-something-new",
        ] {
            assert!(has_sent_ours(&headers(&[(ours, "a")])), "{ours}");
        }
        let others = [
            (PROXY_KEY, "a"),
            ("x-hallkeep-person", "a"),
            ("hallkeeper", "a"),
        ];
        assert!(!has_sent_ours(&headers(&others)));
    }
}
