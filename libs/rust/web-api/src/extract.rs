use std::collections::HashMap;

use axum::extract::{FromRequestParts, Path};
use axum::http::Method;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use lorebay_core::{
    Caller, ConsumedDeparture, OPENED_SIGNAL_SURFACE, WriteOperation, check_comment_namespace,
    check_pin_call, require_space_layouts, resolve_caller_namespace as read_namespace,
};
use lorebay_http::malformed;
pub(crate) use lorebay_http::{ApiJson, ApiQuery};
use serde::de::DeserializeOwned;
use uuid::Uuid;

use crate::problems::ApiProblem;
use crate::{ApiCaller, WebApiState};

/// The caller, once `{namespace}` resolves to its own tenant; anything else is 404 `not_found.generic`.
#[derive(Clone, Debug)]
pub(crate) struct NamespaceCaller(pub Caller);

/// A namespace caller on an operation that can run with a departure notice.
#[derive(Clone, Debug)]
pub(crate) struct RecoveryCaller(pub Caller, pub Option<ConsumedDeparture>);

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

impl<S: WebApiState> FromRequestParts<S> for NamespaceCaller {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        let RecoveryCaller(caller, notice) =
            RecoveryCaller::from_request_parts(parts, state).await?;
        refuse_departure(notice)?;
        Ok(Self(caller))
    }
}

impl<S: WebApiState> FromRequestParts<S> for RecoveryCaller {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        let ApiCaller(caller) = ApiCaller::from_request_parts(parts, state)
            .await
            .map_err(IntoResponse::into_response)?;
        let notice = namespace_departure(parts, state, &caller).await?;
        Ok(Self(caller, notice))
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
        refuse_departure(namespace_departure(parts, state, &caller).await?)?;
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

async fn namespace_departure<S: WebApiState>(
    parts: &mut Parts,
    state: &S,
    caller: &Caller,
) -> Result<Option<ConsumedDeparture>, Response> {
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
    lorebay_core::read_departure_notice(state.library(), caller)
        .await
        .map_err(|error| ApiProblem::internal(error.as_ref()).into_response())
}

fn refuse_departure(notice: Option<ConsumedDeparture>) -> Result<(), Response> {
    match notice {
        Some(notice) => Err(ApiProblem::from(notice.into_refusal()).into_response()),
        None => Ok(()),
    }
}
