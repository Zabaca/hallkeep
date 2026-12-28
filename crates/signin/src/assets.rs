//! The styles, fonts and scripts, built into the program. The colours, type and fonts are the
//! console's own files (ADR 0008).

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::OnceLock;

use axum::http::header;
use axum::response::{IntoResponse, Response};

use crate::Problem;
use crate::site::Part;

const CSS: &str = "text/css; charset=utf-8";
const FONT: &str = "font/woff2";

/// Folder, file, kind and content. The folders are those that the styles name the fonts by.
const FILES: [(&str, &str, &str, &[u8]); 10] = [
    (
        "styles",
        "tokens.css",
        CSS,
        include_bytes!("../../../console/src/styles/tokens.css"),
    ),
    (
        "styles",
        "fonts.css",
        CSS,
        include_bytes!("../../../console/src/styles/fonts.css"),
    ),
    (
        "styles",
        "pages.css",
        CSS,
        include_bytes!("../assets/pages.css"),
    ),
    (
        "scripts",
        "passkey.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../assets/passkey.js"),
    ),
    (
        "scripts",
        "times.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../assets/times.js"),
    ),
    (
        "scripts",
        "focus.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../assets/focus.js"),
    ),
    (
        "scripts",
        "copy.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../assets/copy.js"),
    ),
    (
        "scripts",
        "answer.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../assets/answer.js"),
    ),
    (
        "fonts",
        "next-latin.woff2",
        FONT,
        include_bytes!("../../../console/src/fonts/next-latin.woff2"),
    ),
    (
        "fonts",
        "next-latin-ext.woff2",
        FONT,
        include_bytes!("../../../console/src/fonts/next-latin-ext.woff2"),
    ),
    (
        "fonts",
        "mono-latin.woff2",
        FONT,
        include_bytes!("../../../console/src/fonts/mono-latin.woff2"),
    ),
];

/// Stands in every asset's address, so that a browser asks again when one of them has changed.
pub fn version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION.get_or_init(|| {
        let mut hasher = DefaultHasher::new();
        FILES.hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    })
}

pub async fn send(Part((asked, folder, file)): Part<(String, String, String)>) -> Response {
    let found = FILES
        .iter()
        .find(|(in_folder, name, ..)| *in_folder == folder && *name == file);
    let Some((_, _, kind, content)) = found else {
        return Problem::NotFound.into_response();
    };
    // While copies of two versions run, one can be asked for the other's. What it has will do, and
    // is not kept under the wrong name.
    let caching = if asked == version() {
        "public, max-age=31536000, immutable"
    } else {
        "no-store"
    };
    let headers = [
        (header::CONTENT_TYPE, *kind),
        (header::CACHE_CONTROL, caching),
    ];
    (headers, *content).into_response()
}
