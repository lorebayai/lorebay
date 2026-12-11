use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use lorebay_core::{ByteRange, FileContentRead, read_agent_file_content};
use lorebay_problem::ProblemDocument;
use serde::Deserialize;

use super::headers::download_headers;
use super::upload::FilePath;
use crate::WebApiState;
use crate::extract::{ApiPath, ApiQuery, NamespaceCaller};
use crate::problems::ApiProblem;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ContentQuery {}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/content",
    operation_id = "get_file_url",
    description = "Streams the completed file. The query accepts no parameters.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("file" = String, Path, description = "The file's key or ID"),
        ("Range" = Option<String>, Header, nullable = false, description = "One byte range, such as bytes=0-99, bytes=100-, or bytes=-100. An invalid, multiple, or unsatisfiable range returns the whole file."),
    ),
    responses(
        (status = 200, description = "Whole file bytes. The media type follows the file name.",
            content(("application/octet-stream"), ("application/pdf"), ("image/gif"), ("image/jpeg"), ("image/png"), ("image/webp")),
            headers(
                ("Accept-Ranges" = String, description = "bytes"),
                ("Cache-Control" = String, description = "private, no-store"),
                ("Content-Disposition" = String, description = "Attachment with ASCII and UTF-8 filenames"),
                ("Content-Length" = u64, description = "Number of streamed bytes"),
                ("Content-Security-Policy" = String, description = "sandbox"),
                ("X-Content-Type-Options" = String, description = "nosniff"),
            )
        ),
        (status = 206, description = "Selected file bytes. The media type follows the file name.",
            content(("application/octet-stream"), ("application/pdf"), ("image/gif"), ("image/jpeg"), ("image/png"), ("image/webp")),
            headers(
                ("Accept-Ranges" = String, description = "bytes"),
                ("Cache-Control" = String, description = "private, no-store"),
                ("Content-Disposition" = String, description = "Attachment with ASCII and UTF-8 filenames"),
                ("Content-Length" = u64, description = "Number of streamed bytes"),
                ("Content-Range" = String, description = "Selected byte range and total file size"),
                ("Content-Security-Policy" = String, description = "sandbox"),
                ("X-Content-Type-Options" = String, description = "nosniff"),
            )
        ),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 408, description = "request.timeout", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "file.version_deleted", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; storage.keys_unavailable. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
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
