use axum::Router;
use axum::body::Body;
use axum::extract::rejection::PathRejection;
use axum::extract::{Extension, Path, State};
use axum::http::header::{HeaderName, InvalidHeaderValue};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use lorebay_core::{
    PreviewError, PreviewPart, read_preview_live, read_preview_media, read_preview_rendition,
};
use lorebay_problem::ErrorCode;
use lorebay_types::{Bases, Sha256};

use crate::files::content::range;
use crate::files::headers::range_headers;
use crate::live_mode::{list_header, single_header};
use crate::preview_grants::{GRANT_REFUSED_CODE, grant_refused_message};
use crate::preview_tab::TAB_SCRIPT;
use crate::previews::refusal;
use crate::problems::ApiProblem;
use crate::{GrantPurpose, OpenedGrant, WebApiState, live_scripts_on};

/// Settings `/previews/{token}/live` and `/previews/{token}/tab` need from the host's base URLs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiveSettings {
    pub(crate) preview_base: Option<String>,
    pub(crate) tab_script_hash: String,
    scripts_on_csp: HeaderValue,
    scripts_off_csp: HeaderValue,
}

impl LiveSettings {
    /// Builds the live content policies and tab script hash from the configured bases.
    pub fn from_bases(bases: &Bases) -> Result<Self, InvalidHeaderValue> {
        let ancestors = match &bases.previews {
            Some(previews) => format!(
                "{} {}",
                bases.web.origin().ascii_serialization(),
                previews.origin().ascii_serialization()
            ),
            None => bases.web.origin().ascii_serialization(),
        };
        let policy = |sandbox, script_src| {
            HeaderValue::from_str(&format!(
                "{sandbox}; default-src 'none'; script-src {script_src}; style-src 'unsafe-inline'; \
                 img-src data: blob:; media-src data: blob:; font-src data:; form-action 'none'; \
                 base-uri 'none'; webrtc 'block'; frame-ancestors {ancestors}"
            ))
        };
        let mut digest = Sha256::new();
        digest.update(TAB_SCRIPT.as_bytes());
        Ok(Self {
            preview_base: bases.previews.as_ref().map(|url| url.as_str().to_owned()),
            tab_script_hash: BASE64_STANDARD.encode(digest.finish_bytes()),
            scripts_on_csp: policy("sandbox allow-scripts", "'unsafe-inline' 'unsafe-eval'")?,
            scripts_off_csp: policy("sandbox", "'none'")?,
        })
    }
}

/// The image addresses a preview grant's token opens, with no other sign-in.
pub fn preview_image_routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route("/previews/{token}/still/{width}", get(still::<S>))
        .route("/previews/{token}/display", get(display::<S>))
        .route("/previews/{token}/pages/{n}", get(page::<S>))
        .route("/previews/{token}/pages/{n}/strip", get(page_strip::<S>))
        .route("/previews/{token}/sprite", get(sprite::<S>))
}

/// The live-document address a `frame` preview grant's token opens, with no other sign-in.
pub fn preview_live_routes<S: WebApiState>(settings: LiveSettings) -> Router<S> {
    Router::new()
        .route("/previews/{token}/live", get(live::<S>))
        .layer(Extension(settings))
}

/// The media address a preview grant's token opens, with no other sign-in.
pub fn preview_media_routes<S: WebApiState>() -> Router<S> {
    Router::new().route("/previews/{token}/media", get(media::<S>))
}

const GRANT_REFUSED: ErrorCode = ErrorCode {
    code: GRANT_REFUSED_CODE,
    status: 403,
    title: "Preview ended",
    exit_code: 1,
};
const STILL_WIDTHS: [u32; 3] = [240, 480, 960];

async fn still<S: WebApiState>(
    State(state): State<S>,
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<Response, Response> {
    let Path((token, width)) = path.map_err(|_| refused())?;
    let part = STILL_WIDTHS
        .into_iter()
        .find(|known| known.to_string() == width)
        .map(PreviewPart::Still);
    image(&state, &token, part).await
}

async fn display<S: WebApiState>(
    State(state): State<S>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, Response> {
    let Path(token) = path.map_err(|_| refused())?;
    image(&state, &token, Some(PreviewPart::Display)).await
}

async fn page<S: WebApiState>(
    State(state): State<S>,
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<Response, Response> {
    let Path((token, number)) = path.map_err(|_| refused())?;
    image(&state, &token, page_number(&number).map(PreviewPart::Page)).await
}

async fn page_strip<S: WebApiState>(
    State(state): State<S>,
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<Response, Response> {
    let Path((token, number)) = path.map_err(|_| refused())?;
    let part = page_number(&number).map(PreviewPart::PageStrip);
    image(&state, &token, part).await
}

async fn sprite<S: WebApiState>(
    State(state): State<S>,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, Response> {
    let Path(token) = path.map_err(|_| refused())?;
    image(&state, &token, Some(PreviewPart::Sprite)).await
}

fn page_number(text: &str) -> Option<u32> {
    let number = text.parse::<u32>().ok()?;
    (number > 0 && number.to_string() == text).then_some(number)
}

async fn image<S: WebApiState>(
    state: &S,
    token: &str,
    part: Option<PreviewPart>,
) -> Result<Response, Response> {
    let grant = opened(state, token).await?;
    let part = part
        .filter(|_| grant.purpose == GrantPurpose::Rendition)
        .ok_or_else(not_found)?;
    let image = read_preview_rendition(
        (state.library(), state.file_streams()),
        &grant.caller,
        grant.version_id,
        part,
    )
    .await
    .map_err(hidden)?
    .ok_or_else(not_found)?;
    let headers = [
        (header::CONTENT_TYPE, image.media_type.to_owned()),
        (header::CONTENT_LENGTH, image.length.to_string()),
    ];
    Ok((headers, Body::from_stream(image.bytes)).into_response())
}

async fn media<S: WebApiState>(
    State(state): State<S>,
    path: Result<Path<String>, PathRejection>,
    asked: HeaderMap,
) -> Result<Response, Response> {
    let Path(token) = path.map_err(|_| refused())?;
    let grant = opened(&state, &token).await?;
    if grant.purpose != GrantPurpose::Media {
        return Err(not_found());
    }
    let media = read_preview_media(
        (state.library(), state.file_streams()),
        &grant.caller,
        grant.version_id,
        range(&asked),
    )
    .await
    .map_err(hidden)?
    .ok_or_else(not_found)?;
    let length = media
        .range
        .as_ref()
        .map_or(media.size, |range| range.end - range.start);
    let mut headers = HeaderMap::from_iter([
        (
            header::CONTENT_TYPE,
            HeaderValue::from_static(media.media_type),
        ),
        (header::CONTENT_LENGTH, HeaderValue::from(length)),
    ]);
    let status = range_headers(&mut headers, media.range.as_ref(), media.size)
        .map_err(|error| ApiProblem::internal(&error).into_response())?;
    Ok((status, headers, Body::from_stream(media.bytes)).into_response())
}

async fn live<S: WebApiState>(
    State(state): State<S>,
    Extension(settings): Extension<LiveSettings>,
    asked: HeaderMap,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, Response> {
    if single_header(&asked, "sec-fetch-dest") != Some("iframe") {
        return Err(not_found());
    }
    let Path(token) = path.map_err(|_| refused())?;
    let grant = opened(&state, &token).await?;
    if !matches!(grant.purpose, GrantPurpose::Frame | GrantPurpose::Tab) {
        return Err(not_found());
    }
    let ua = list_header(&asked, "sec-ch-ua");
    let ua_platform = single_header(&asked, "sec-ch-ua-platform");
    let scripts = live_scripts_on(settings.preview_base.is_some(), ua.as_deref(), ua_platform);
    let document = read_preview_live(
        (state.library(), state.file_streams()),
        &grant.caller,
        grant.version_id,
        scripts,
    )
    .await
    .map_err(hidden)?
    .ok_or_else(not_found)?;
    let policy = if scripts {
        settings.scripts_on_csp
    } else {
        settings.scripts_off_csp
    };
    let headers = [
        (
            header::CONTENT_TYPE,
            HeaderValue::from_static(document.media_type),
        ),
        (header::CONTENT_LENGTH, HeaderValue::from(document.length)),
        (header::CONTENT_SECURITY_POLICY, policy),
        (
            HeaderName::from_static("connection-allowlist"),
            HeaderValue::from_static("()"),
        ),
        (
            HeaderName::from_static("x-dns-prefetch-control"),
            HeaderValue::from_static("off"),
        ),
        (
            header::VARY,
            HeaderValue::from_static("Sec-CH-UA, Sec-CH-UA-Platform"),
        ),
    ];
    Ok((headers, Body::from_stream(document.bytes)).into_response())
}

async fn opened<S: WebApiState>(state: &S, token: &str) -> Result<OpenedGrant, Response> {
    state
        .open_preview_grant(token)
        .await
        .map_err(|error| ApiProblem::from(error).into_response())?
        .ok_or_else(refused)
}

/// The address signs nobody in, so only this server's own faults say more than the 403.
pub(crate) fn hidden(error: PreviewError) -> Response {
    let response = refusal(error).into_response();
    if response.status().is_server_error() {
        response
    } else {
        refused()
    }
}

pub(crate) fn not_found() -> Response {
    ApiProblem::not_found().into_response()
}

pub(crate) fn refused() -> Response {
    ApiProblem::new(GRANT_REFUSED, grant_refused_message()).into_response()
}
