use axum::Router;
use axum::body::Body;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use lorebay_core::{PreviewPart, read_preview_rendition};
use lorebay_problem::ErrorCode;

use crate::preview_grants::{GRANT_REFUSED_CODE, GRANT_REFUSED_DETAIL};
use crate::previews::refusal;
use crate::problems::ApiProblem;
use crate::{GrantPurpose, WebApiState};

/// The image addresses a preview grant's token opens, with no other sign-in.
pub fn preview_image_routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route("/previews/{token}/still/{width}", get(still::<S>))
        .route("/previews/{token}/display", get(display::<S>))
        .route("/previews/{token}/pages/{n}", get(page::<S>))
        .route("/previews/{token}/pages/{n}/strip", get(page_strip::<S>))
        .route("/previews/{token}/sprite", get(sprite::<S>))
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
    let grant = state
        .open_preview_grant(token)
        .await
        .map_err(|error| ApiProblem::from(error).into_response())?
        .ok_or_else(refused)?;
    let not_found = || ApiProblem::not_found().into_response();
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
    .map_err(|error| {
        // The address signs nobody in, so only this server's own faults say more than the 403.
        let response = refusal(error).into_response();
        if response.status().is_server_error() {
            response
        } else {
            refused()
        }
    })?
    .ok_or_else(not_found)?;
    let headers = [
        (header::CONTENT_TYPE, image.media_type.to_owned()),
        (header::CONTENT_LENGTH, image.length.to_string()),
    ];
    Ok((headers, Body::from_stream(image.bytes)).into_response())
}

fn refused() -> Response {
    ApiProblem::new(GRANT_REFUSED, GRANT_REFUSED_DETAIL).into_response()
}
