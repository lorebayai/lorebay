use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use lorebay_core::{ByteRange, FileContentRead, read_agent_file_content};
use serde::Deserialize;

use super::headers::download_headers;
use super::upload::FilePath;
use crate::WebApiState;
use crate::extract::{ApiPath, ApiQuery, NamespaceCaller};
use crate::problems::ApiProblem;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ContentQuery {}

pub(super) async fn content<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<FilePath>,
    ApiQuery(_query): ApiQuery<ContentQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiProblem> {
    let file = read_agent_file_content(
        state.library(),
        state.file_streams(),
        &caller,
        FileContentRead {
            space: &path.space,
            key: &path.file,
            range: range(&headers),
        },
    )
    .await?;
    let length = file
        .range
        .as_ref()
        .map_or(file.size, |range| range.end - range.start);
    let mut headers =
        download_headers(&file.file_name, length).map_err(|error| ApiProblem::internal(&error))?;
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    let status = if let Some(range) = &file.range {
        headers.insert(
            header::CONTENT_RANGE,
            HeaderValue::from_str(&format!(
                "bytes {}-{}/{}",
                range.start,
                range.end - 1,
                file.size
            ))
            .map_err(|error| ApiProblem::internal(&error))?,
        );
        StatusCode::PARTIAL_CONTENT
    } else {
        StatusCode::OK
    };
    Ok((status, headers, Body::from_stream(file.bytes)).into_response())
}

fn range(headers: &HeaderMap) -> Option<ByteRange> {
    if headers.get_all(header::RANGE).iter().count() != 1 {
        return None;
    }
    let range = headers
        .get(header::RANGE)?
        .to_str()
        .ok()?
        .strip_prefix("bytes=")?;
    let (from, to) = range.split_once('-')?;
    let number = |value: &str| {
        (!value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| value.parse::<u64>().ok())
            .flatten()
    };
    match (from, to) {
        ("", to) => number(to).map(ByteRange::Suffix),
        (from, "") => number(from).map(ByteRange::From),
        (from, to) => Some(ByteRange::FromTo(number(from)?, number(to)?)),
    }
}
