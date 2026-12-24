use std::collections::HashMap;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Path, Query, Request};
use axum::http::header::CONTENT_TYPE;
use axum::http::request::Parts;
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use lorebay_core::{
    Caller, OPENED_SIGNAL_SURFACE, WriteOperation, check_comment_namespace, check_pin_call,
    require_space_layouts, resolve_caller_namespace as read_namespace,
};
use lorebay_http::{DEFAULT_BODY_LIMIT, malformed, payload_too_large, unsupported_media_type};
use serde::de::DeserializeOwned;
use uuid::Uuid;

use crate::problems::ApiProblem;
use crate::{ApiCaller, WebApiState};

/// The caller, once `{namespace}` resolves to its own tenant; anything else is 404 `not_found.generic`.
#[derive(Clone, Debug)]
pub(crate) struct NamespaceCaller(pub Caller);

/// A verified person in the named namespace.
#[derive(Clone, Debug)]
pub(crate) struct CommentCaller(pub Caller);

/// A [`NamespaceCaller`] who may use space layouts; a CLI or agent is refused before the namespace.
#[derive(Clone, Debug)]
pub(crate) struct LayoutCaller(pub Caller);

/// A verified person in the named namespace.
#[derive(Clone, Debug)]
pub(crate) struct PinCaller(pub Caller);

/// A path whose segments don't parse is 404 `not_found.generic`.
#[derive(Clone, Debug)]
pub(crate) struct ApiPath<T>(pub T);

/// A query that doesn't deserialize is 400 `validation.malformed`.
#[derive(Clone, Debug)]
pub(crate) struct ApiQuery<T>(pub T);

/// A JSON body of at most `LIMIT` bytes; 415 without a JSON content type, 413 past the limit, 400 when it doesn't deserialize.
#[derive(Clone, Debug)]
pub(crate) struct ApiJson<T, const LIMIT: usize = DEFAULT_BODY_LIMIT>(pub T);

impl<S: WebApiState> FromRequestParts<S> for NamespaceCaller {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        let ApiCaller(caller) = ApiCaller::from_request_parts(parts, state)
            .await
            .map_err(IntoResponse::into_response)?;
        require_namespace(parts, state, &caller).await?;
        Ok(Self(caller))
    }
}

impl<S: WebApiState> FromRequestParts<S> for LayoutCaller {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        let ApiCaller(caller) = ApiCaller::from_request_parts(parts, state)
            .await
            .map_err(IntoResponse::into_response)?;
        require_space_layouts(state.library(), &caller)
            .map_err(|error| ApiProblem::from(error).into_response())?;
        require_namespace(parts, state, &caller).await?;
        Ok(Self(caller))
    }
}

impl<S: WebApiState> FromRequestParts<S> for CommentCaller {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        let ApiCaller(caller) = ApiCaller::from_request_parts(parts, state)
            .await
            .map_err(IntoResponse::into_response)?;
        let ApiPath(params) = ApiPath::<HashMap<String, String>>::from_request_parts(parts, state)
            .await
            .map_err(IntoResponse::into_response)?;
        let namespace = params
            .get("namespace")
            .ok_or_else(|| ApiProblem::not_found().into_response())?;
        check_comment_namespace(state.library(), &caller, namespace)
            .await
            .map_err(|error| ApiProblem::from(error).into_response())?;
        Ok(Self(caller))
    }
}

impl<S: WebApiState> FromRequestParts<S> for PinCaller {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        let ApiCaller(caller) = ApiCaller::from_request_parts(parts, state)
            .await
            .map_err(IntoResponse::into_response)?;
        let ApiPath(params) = ApiPath::<HashMap<String, String>>::from_request_parts(parts, state)
            .await
            .map_err(IntoResponse::into_response)?;
        let namespace = params
            .get("namespace")
            .ok_or_else(|| ApiProblem::not_found().into_response())?;
        let space = params
            .get("space")
            .ok_or_else(|| ApiProblem::not_found().into_response())?;
        let operation = match parts.method {
            Method::POST if params.contains_key("record") => WriteOperation::MovePin.into(),
            Method::POST => WriteOperation::AddPin.into(),
            Method::DELETE => WriteOperation::RemovePin.into(),
            _ => "list_pins".into(),
        };
        check_pin_call(state.library(), &caller, namespace, operation, space)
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

/// An `opening` query argument: a UUIDv7, refused where the opened signal isn't released.
pub(crate) fn opening_id<S: WebApiState>(
    state: &S,
    opening: Option<&str>,
) -> Result<Option<Uuid>, ApiProblem> {
    let Some(opening) = opening else {
        return Ok(None);
    };
    let released = &state.library().settings().released;
    if !released.contains(OPENED_SIGNAL_SURFACE) {
        return Err(lorebay_http::feature_unsupported("opened_signal").into());
    }
    match Uuid::parse_str(opening) {
        Ok(id) if id.get_version_num() == 7 => Ok(Some(id)),
        _ => Err(malformed().into()),
    }
}

/// Refuses a caller outside the path's namespace, then one still owed a departure notice.
async fn require_namespace<S: WebApiState>(
    parts: &mut Parts,
    state: &S,
    caller: &Caller,
) -> Result<(), Response> {
    let Ok(Path(params)) = Path::<HashMap<String, String>>::from_request_parts(parts, state).await
    else {
        return Err(ApiProblem::not_found().into_response());
    };
    let slug = params
        .get("namespace")
        .ok_or_else(|| ApiProblem::not_found().into_response())?;
    read_namespace(state.library(), caller, slug)
        .await
        .map_err(|error| ApiProblem::from(error).into_response())?;
    if let Some(notice) = lorebay_core::consume_departure_notice(state.library(), caller)
        .await
        .map_err(|error| ApiProblem::internal(error.as_ref()).into_response())?
    {
        return Err(ApiProblem::from(notice.into_refusal()).into_response());
    }
    Ok(())
}
