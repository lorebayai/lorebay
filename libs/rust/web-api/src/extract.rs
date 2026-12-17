use std::collections::HashMap;

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Path, Query, Request};
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use lorebay_core::{Caller, resolve_caller_namespace as read_namespace};
use lorebay_http::{DEFAULT_BODY_LIMIT, malformed, payload_too_large, unsupported_media_type};
use serde::de::DeserializeOwned;

use crate::problems::ApiProblem;
use crate::{ApiCaller, WebApiState};

/// The caller, once `{namespace}` resolves to its own tenant; anything else is 404 `not_found.generic`.
#[derive(Clone, Debug)]
pub(crate) struct NamespaceCaller(pub Caller);

/// The caller, once `{namespace}` resolves to its own tenant, without consuming any departure notice.
#[derive(Clone, Debug)]
pub(crate) struct NamespaceScopeCaller(pub Caller);

/// A path whose segments don't parse is 404 `not_found.generic`.
#[derive(Clone, Debug)]
pub(crate) struct ApiPath<T>(pub T);

/// A query that doesn't deserialize is 400 `validation.malformed`.
#[derive(Clone, Debug)]
pub(crate) struct ApiQuery<T>(pub T);

/// A JSON body of at most `LIMIT` bytes; 415 without a JSON content type, 413 past the limit, 400 when it doesn't deserialize.
#[derive(Clone, Debug)]
pub(crate) struct ApiJson<T, const LIMIT: usize = DEFAULT_BODY_LIMIT>(pub T);

/// An optional JSON body of at most `LIMIT` bytes; empty bodies and JSON `null` decode as `T::default()`.
#[derive(Clone, Debug)]
pub(crate) struct OptionalApiJson<T, const LIMIT: usize = DEFAULT_BODY_LIMIT>(pub T);

impl<S: WebApiState> FromRequestParts<S> for NamespaceCaller {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        let NamespaceScopeCaller(caller) =
            NamespaceScopeCaller::from_request_parts(parts, state).await?;
        check_departure_notice(state, &caller)
            .await
            .map_err(IntoResponse::into_response)?;
        Ok(Self(caller))
    }
}

impl<S: WebApiState> FromRequestParts<S> for NamespaceScopeCaller {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        let ApiCaller(caller) = ApiCaller::from_request_parts(parts, state)
            .await
            .map_err(IntoResponse::into_response)?;
        let Ok(Path(params)) =
            Path::<HashMap<String, String>>::from_request_parts(parts, state).await
        else {
            return Err(ApiProblem::not_found().into_response());
        };
        let slug = params
            .get("namespace")
            .ok_or_else(|| ApiProblem::not_found().into_response())?;
        read_namespace(state.library(), &caller, slug)
            .await
            .map_err(|error| ApiProblem::from(error).into_response())?;
        Ok(Self(caller))
    }
}

impl<S: Send + Sync, T: DeserializeOwned + Send> FromRequestParts<S> for ApiPath<T> {
    type Rejection = ApiProblem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiProblem> {
        Path::<T>::from_request_parts(parts, state)
            .await
            .map(|Path(value)| Self(value))
            .map_err(|_| ApiProblem::not_found())
    }
}

impl<S: Send + Sync, T: DeserializeOwned> FromRequestParts<S> for ApiQuery<T> {
    type Rejection = ApiProblem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiProblem> {
        Query::<T>::from_request_parts(parts, state)
            .await
            .map(|Query(value)| Self(value))
            .map_err(|_| malformed().into())
    }
}

impl<S: Send + Sync, T: DeserializeOwned, const LIMIT: usize> FromRequest<S> for ApiJson<T, LIMIT> {
    type Rejection = ApiProblem;

    async fn from_request(mut request: Request, state: &S) -> Result<Self, ApiProblem> {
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
        DefaultBodyLimit::max(LIMIT).apply(&mut request);
        match Json::<T>::from_request(request, state).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(JsonRejection::MissingJsonContentType(_)) => Err(unsupported_media_type(
                content_type
                    .as_deref()
                    .unwrap_or("a body without a Content-Type"),
            )
            .into()),
            Err(rejection) if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE => {
                Err(payload_too_large(LIMIT).into())
            }
            Err(_) => Err(malformed().into()),
        }
    }
}

impl<S: Send + Sync, T: DeserializeOwned + Default, const LIMIT: usize> FromRequest<S>
    for OptionalApiJson<T, LIMIT>
{
    type Rejection = ApiProblem;

    async fn from_request(mut request: Request, state: &S) -> Result<Self, ApiProblem> {
        let headers = request.headers().clone();
        DefaultBodyLimit::max(LIMIT).apply(&mut request);
        let bytes = Bytes::from_request(request, state).await.map_err(|error| {
            if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
                ApiProblem::from(payload_too_large(LIMIT))
            } else {
                ApiProblem::from(malformed())
            }
        })?;
        if bytes.is_empty() {
            return Ok(Self(T::default()));
        }
        let mut inner = Request::new(Body::from(bytes));
        *inner.headers_mut() = headers;
        let ApiJson(value) = ApiJson::<Option<T>, LIMIT>::from_request(inner, state).await?;
        Ok(Self(value.unwrap_or_default()))
    }
}

pub(crate) async fn check_departure_notice<S: WebApiState>(
    state: &S,
    caller: &Caller,
) -> Result<(), ApiProblem> {
    if let Some(notice) = lorebay_core::consume_departure_notice(state.library(), caller)
        .await
        .map_err(|error| ApiProblem::internal(error.as_ref()))?
    {
        return Err(ApiProblem::from(notice.into_refusal()));
    }
    Ok(())
}
