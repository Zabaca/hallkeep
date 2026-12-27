//! The console as `bun run build` makes it, served from the program itself (ADR 0008). It is a page
//! that asks the API for all it shows, so nothing here knows what is in it.
//!
//! It is under `/console/<organization>/...`. What only the server answers there begins with an
//! underscore, which no organization's short name can have. It also takes someone whose session is
//! over to the sign-in page, and back to where they were.

use axum::Router;
use axum::extract::{Path, Request};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use hallkeep_core::{Outage, Sessions, SignIns, Tries, Waiting};
use time::Duration;

mod signing_in;

/// What it needs of the database.
pub trait Storage: SignIns + Waiting + Sessions + Tries + Clone + 'static {}

impl<S: SignIns + Waiting + Sessions + Tries + Clone + 'static> Storage for S {}

/// What a person can be told on the way to the sign-in page, which is drawn elsewhere so that all of
/// Hallkeep's look the same. `asked` is the headers of whoever is to read it.
pub trait Pages: Clone + Send + Sync + 'static {
    fn too_many_tries(&self, wait: Duration, asked: &HeaderMap) -> Response;

    /// Something of ours did not work. The reference finds the line in the log that says what it was.
    fn failed(
        &self,
        outage: Option<Outage>,
        reference: Option<String>,
        asked: &HeaderMap,
    ) -> Response;
}

#[derive(Clone)]
struct App<S, P> {
    storage: S,
    pages: P,
}

/// A file of the console, as it is and compressed.
struct File {
    /// Under `/console/`.
    name: &'static str,
    plain: &'static [u8],
    gzip: Option<&'static [u8]>,
    brotli: Option<&'static [u8]>,
}

/// Sorted by name. Empty when the console was not there to be included.
static FILES: &[File] = include!(concat!(env!("OUT_DIR"), "/files.rs"));

/// Said in its place. The styles are those of the sign-in pages.
const NOT_INCLUDED: &str = include_str!("../assets/not_included.html");

pub fn routes<S: Storage, P: Pages>(storage: S, pages: P) -> Router {
    Router::new()
        .route("/console", get(page))
        .route("/console/", get(page))
        .route("/console/{*path}", get(page))
        .route("/console/_assets/{file}", get(asset))
        .route("/console/_sign-in", get(signing_in::go::<S, P>))
        .route("/console/_back", get(signing_in::back::<S, P>))
        .layer(from_fn(protect))
        .with_state(App { storage, pages })
}

/// The same for every address: which page it is, and that there is none, the console says itself.
async fn page(headers: HeaderMap) -> Response {
    match found("index.html") {
        Some(file) => answer(file, &headers, "no-store"),
        None => {
            let kind = [(header::CONTENT_TYPE, "text/html; charset=utf-8")];
            (StatusCode::NOT_FOUND, kind, NOT_INCLUDED).into_response()
        }
    }
}

/// Its name changes with what is in it, so it is kept for ever.
async fn asset(headers: HeaderMap, Path(name): Path<String>) -> Response {
    match found(&format!("_assets/{name}")) {
        Some(file) => answer(file, &headers, "public, max-age=31536000, immutable"),
        None => {
            // From a copy of another version, while two run. The console then loads itself again.
            (StatusCode::NOT_FOUND, "There is no such file.\n").into_response()
        }
    }
}

fn found(name: &str) -> Option<&'static File> {
    let at = FILES.binary_search_by(|file| file.name.cmp(name)).ok()?;
    FILES.get(at)
}

fn answer(file: &File, asked: &HeaderMap, caching: &'static str) -> Response {
    let (encoding, body) = pick(file, asked);
    let mut response = (
        [
            (header::CONTENT_TYPE, kind(file.name)),
            (header::CACHE_CONTROL, caching),
            (header::VARY, "accept-encoding"),
        ],
        body,
    )
        .into_response();
    if let Some(encoding) = encoding {
        let headers = response.headers_mut();
        headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static(encoding));
    }
    response
}

/// The smallest form that whoever asks can read.
fn pick(file: &File, asked: &HeaderMap) -> (Option<&'static str>, &'static [u8]) {
    let takes = |wanted: &str| {
        let sent = asked.get_all(header::ACCEPT_ENCODING).into_iter();
        let sent = sent.filter_map(|value| value.to_str().ok());
        let mut codings = sent.flat_map(|value| value.split(','));
        codings.any(|coding| {
            let mut parts = coding.split(';').map(str::trim);
            let named = parts
                .next()
                .is_some_and(|it| it.eq_ignore_ascii_case(wanted));
            // `q=0` is how a coding is refused.
            let weight = parts.find_map(|part| part.strip_prefix("q="));
            named && weight.is_none_or(|weight| weight.parse().is_ok_and(|it: f32| it > 0.0))
        })
    };
    match (file.brotli, file.gzip) {
        (Some(brotli), _) if takes("br") => (Some("br"), brotli),
        (_, Some(gzip)) if takes("gzip") => (Some("gzip"), gzip),
        _ => (None, file.plain),
    }
}

fn kind(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, ending)| ending) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    }
}

const PROTECTION: [(HeaderName, HeaderValue); 6] = [
    (
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self'; connect-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'",
        ),
    ),
    (header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY")),
    (
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    ),
    (
        header::REFERRER_POLICY,
        HeaderValue::from_static("same-origin"),
    ),
    (
        HeaderName::from_static("cross-origin-opener-policy"),
        HeaderValue::from_static("same-origin"),
    ),
    (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
];

async fn protect(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    for (name, value) in PROTECTION {
        // What a file says of its own caching stays.
        response.headers_mut().entry(name).or_insert(value);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: File = File {
        name: "_assets/a.js",
        plain: b"plain",
        gzip: Some(b"gzip"),
        brotli: Some(b"brotli"),
    };

    #[test]
    fn a_file_is_sent_in_the_smallest_form_that_is_read() {
        let sent = |asked: &str, file: &File| {
            let mut headers = HeaderMap::new();
            headers.insert(
                header::ACCEPT_ENCODING,
                HeaderValue::from_str(asked).unwrap(),
            );
            pick(file, &headers).0
        };
        for asked in [
            "gzip, deflate, br, zstd",
            "br",
            "BR;q=0.5,gzip",
            "gzip , br ; q=1",
        ] {
            assert_eq!(sent(asked, &FILE), Some("br"), "{asked}");
        }
        for asked in ["gzip", "br;q=0, gzip", "br;q=no,gzip;q=0.1", "brr,gzip"] {
            assert_eq!(sent(asked, &FILE), Some("gzip"), "{asked}");
        }
        for asked in ["", "identity", "gzip;q=0", "deflate, zstd", ";br"] {
            assert_eq!(sent(asked, &FILE), None, "{asked}");
        }
        let font = File {
            gzip: None,
            brotli: None,
            ..FILE
        };
        assert_eq!(sent("gzip, br", &font), None);
        assert_eq!(pick(&FILE, &HeaderMap::new()), (None, &b"plain"[..]));
    }

    #[test]
    fn a_file_says_what_it_is_how_long_it_is_kept_and_how_it_is_packed() {
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT_ENCODING, HeaderValue::from_static("br"));
        let sent = answer(&FILE, &headers, "immutable");
        let header = |name| sent.headers().get(name).unwrap().to_str().unwrap();
        assert_eq!(
            header(header::CONTENT_TYPE),
            "text/javascript; charset=utf-8"
        );
        assert_eq!(header(header::CACHE_CONTROL), "immutable");
        assert_eq!(header(header::CONTENT_ENCODING), "br");
        assert_eq!(header(header::VARY), "accept-encoding");
    }

    #[test]
    fn what_is_included_has_a_page_and_kinds_that_are_known() {
        assert!(FILES.is_sorted_by_key(|file| file.name));
        assert_eq!(FILES.is_empty(), found("index.html").is_none());
        for file in FILES {
            assert_ne!(kind(file.name), "application/octet-stream", "{}", file.name);
        }
    }
}
