//! A picture of a look, which a page of the way in shows to somebody who is not signed in yet. So
//! anybody can fetch it who knows the organization and the picture's hash, and nobody learns from an
//! address that gives nothing whether either of them is there.

use axum::extract::State;
use axum::http::header::{self, HeaderName};
use axum::response::{IntoResponse, Response};
use hallkeep_core::OrganizationId;
use uuid::Uuid;

use crate::site::Part;
use crate::{App, Problem, Storage};

/// The bytes were drawn anew by us, and are kept as a PNG. Whatever they are, no browser runs them.
const ALONE: &str = "default-src 'none'; sandbox";
const RESOURCE_POLICY: HeaderName = HeaderName::from_static("cross-origin-resource-policy");

/// The answer that carries a picture, kept by a browser as `caching` says.
pub(crate) fn answer(png: Vec<u8>, caching: &'static str) -> Response {
    let headers = [
        (header::CONTENT_TYPE, "image/png"),
        (header::CACHE_CONTROL, caching),
        (header::CONTENT_SECURITY_POLICY, ALONE),
        (RESOURCE_POLICY, "same-origin"),
    ];
    (headers, png).into_response()
}

pub async fn send<S: Storage>(
    State(app): State<App<S>>,
    Part((organization, file)): Part<(String, String)>,
) -> Response {
    let hash = file.strip_suffix(".png");
    let (Ok(organization), Some(hash)) = (Uuid::try_parse(&organization), hash) else {
        return Problem::NotFound.into_response();
    };
    let organization = OrganizationId::from_uuid(organization);
    match app.storage.picture(organization, hash).await {
        // A name is of its bytes. A day, so that one that was taken away is gone soon.
        Ok(Some(png)) => answer(png.to_vec(), "public, max-age=86400"),
        Ok(None) => Problem::NotFound.into_response(),
        Err(error) => Problem::failed(error).into_response(),
    }
}
