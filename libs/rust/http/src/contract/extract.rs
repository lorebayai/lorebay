use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Query, Request};
use http::StatusCode;
use http::header::CONTENT_TYPE;
use http::request::Parts;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};

use crate::{
    HttpLimits, ProblemResponse, malformed, missing_content_type, payload_too_large,
    unsupported_media_type,
};

/// Extracts a typed query string.
///
/// Rejects with 400 `validation.malformed` when the query string cannot be deserialized as `T`.
#[derive(Clone, Debug)]
pub struct ApiQuery<T>(pub T);

/// Extracts a JSON request body of at most `LIMIT` bytes, or the server's `body.limit` when `LIMIT` is `0` (the default).
///
/// Rejects with [`ProblemResponse`]:
/// - 415 `validation.unsupported_media_type` when `Content-Type` is missing or not JSON,
/// - 413 `validation.payload_too_large` when the body exceeds the active limit,
/// - 400 `validation.malformed` when the body cannot be read or deserialized as `T`.
///
/// Reads `Content-Type` before applying the limit, so a missing or non-JSON media type is reported
/// first with the same problem shapes used by `lorebay-web-api` and `lorebay-auth`.
#[derive(Clone, Debug)]
pub struct ApiJson<T, const LIMIT: usize = 0>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequestParts<S> for ApiQuery<T> {
    type Rejection = ProblemResponse;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ProblemResponse> {
        Query::<T>::from_request_parts(parts, state)
            .await
            .map(|Query(value)| Self(value))
            .map_err(|_| malformed().into())
    }
}

impl<S: Send + Sync, T: DeserializeOwned, const LIMIT: usize> FromRequest<S> for ApiJson<T, LIMIT> {
    type Rejection = ProblemResponse;

    async fn from_request(mut request: Request, state: &S) -> Result<Self, ProblemResponse> {
        let content_type = request
            .headers()
            .get(CONTENT_TYPE)
            .map(|value| {
                String::from_utf8_lossy(value.as_bytes())
                    .split(';')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_lowercase()
            })
            .filter(|value| !value.is_empty());
        let limit = match LIMIT {
            0 => HttpLimits::of(request.extensions()).body_limit,
            own => own,
        };
        DefaultBodyLimit::max(limit).apply(&mut request);
        match Json::<T>::from_request(request, state).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(JsonRejection::MissingJsonContentType(_)) => Err(content_type
                .as_deref()
                .map_or_else(missing_content_type, unsupported_media_type)
                .into()),
            Err(rejection) if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE => {
                Err(payload_too_large(limit).into())
            }
            Err(_) => Err(malformed().into()),
        }
    }
}

/// Deserializes a present field as `Some(value)`.
///
/// With `#[serde(default, deserialize_with = "present")]`:
/// - on an `Option<T>`, an absent field stays `None` while an explicit `null` is rejected unless
///   `T` itself accepts `null`;
/// - on an `Option<Option<T>>`, an absent field stays `None` while an explicit `null` becomes
///   `Some(None)`.
pub fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}
