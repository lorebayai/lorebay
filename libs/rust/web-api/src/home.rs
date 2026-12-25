use axum::extract::{FromRequest, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use lorebay_core::{
    CallTarget, Caller, Home, LayoutChange, PinChange, Write, WriteCall, WriteOperation, Written,
    add_home_open, change_home_layout, change_home_pins, change_home_template, create_home_layout,
    get_home_layout, hide_home_suggestion, require_home, restore_home_layout, write_once,
};
use lorebay_http::{
    IdempotencyKey, OutcomeResponse, RecordedOutcome, WriteOutcome, WriteResult, idempotency_layer,
};
use lorebay_messages::{Message, message};
use lorebay_problem::ProblemDocument;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

use crate::extract::{ApiJson, ApiPath};
use crate::idempotency::keyed_write;
use crate::problems::ApiProblem;
use crate::{ApiCaller, WebApiState, messages};

const LAYOUT: &str = "/namespaces/{namespace}/home/layout";
const RESTORE: &str = "/namespaces/{namespace}/home/layout/restore";
const OPENS: &str = "/namespaces/{namespace}/home/opens";
const TEMPLATE: &str = "/namespaces/{namespace}/home/template";
const PINS: &str = "/namespaces/{namespace}/home/pins";
const HIDE: &str = "/namespaces/{namespace}/home/suggestions/{suggestion}/hide";

/// Mounts browser Home operations under the host's internal API prefix.
pub fn home_routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(LAYOUT, get(read::<S>).post(create::<S>).patch(change::<S>))
        .route(RESTORE, post(restore::<S>))
        .route(OPENS, post(open::<S>))
        .route(TEMPLATE, patch(template::<S>))
        .route(PINS, patch(pins::<S>))
        .route(HIDE, post(hide::<S>))
        .route_layer(idempotency_layer())
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TemplateBody {
    template: String,
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct OpenBody {
    kind: String,
}

#[derive(Deserialize)]
pub(crate) struct HidePath {
    namespace: String,
    suggestion: String,
}

#[utoipa::path(
    get, path = "/v1/namespaces/{namespace}/home/layout", operation_id = "get_home_layout",
    extensions(("x-internal" = json!(true))),
    params(("namespace" = String, Path, description = "The namespace's slug or ID")),
    responses(
        (status = 200, body = Home),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(namespace): ApiPath<String>,
) -> Result<Json<Home>, ApiProblem> {
    Ok(Json(
        get_home_layout(state.library(), &caller, &namespace).await?,
    ))
}

#[utoipa::path(
    post, path = "/v1/namespaces/{namespace}/home/layout", operation_id = "create_home_layout",
    extensions(("x-internal" = json!(true))),
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("Idempotency-Key" = Option<String>, Header)),
    responses(
        (status = 200, body = WriteResult<Home>),
        (status = 201, body = WriteResult<Home>),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn create<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(namespace): ApiPath<String>,
    key: Option<IdempotencyKey>,
) -> Result<Response, ApiProblem> {
    let call = (WriteOperation::CreateHomeLayout, "POST", LAYOUT);
    mutate(
        &state,
        &caller,
        &namespace,
        (key, call, None::<&()>),
        async |write| {
            let (created, home) = create_home_layout(write, &caller, &namespace).await?;
            let status = if created {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            };
            Ok((status, Some(home)))
        },
    )
    .await
}

#[utoipa::path(
    patch, path = "/v1/namespaces/{namespace}/home/layout", operation_id = "change_home_layout",
    extensions(("x-internal" = json!(true))),
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("Idempotency-Key" = Option<String>, Header)),
    request_body = LayoutChange,
    responses(
        (status = 200, body = WriteResult<Home>),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "home.layout_changed; home.too_many_widgets", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn change<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(namespace): ApiPath<String>,
    key: Option<IdempotencyKey>,
    request: Request,
) -> Result<Response, ApiProblem> {
    let shape = message!(messages, "web-api-validation-failed-home-layout-body");
    let body: LayoutChange = body(&state, &caller, request, shape).await?;
    let call = (WriteOperation::ChangeHomeLayout, "PATCH", LAYOUT);
    let keyed = (key, call, Some(&body));
    mutate(&state, &caller, &namespace, keyed, async |write| {
        let home = change_home_layout(write, &caller, &namespace, body.clone()).await?;
        Ok((StatusCode::OK, Some(home)))
    })
    .await
}

#[utoipa::path(
    patch, path = "/v1/namespaces/{namespace}/home/template", operation_id = "change_home_template",
    extensions(("x-internal" = json!(true))),
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("Idempotency-Key" = Option<String>, Header)),
    request_body = TemplateBody,
    responses(
        (status = 200, body = WriteResult<Home>),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn template<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(namespace): ApiPath<String>,
    key: Option<IdempotencyKey>,
    request: Request,
) -> Result<Response, ApiProblem> {
    let shape = message!(messages, "web-api-validation-failed-home-template-body");
    let body: TemplateBody = body(&state, &caller, request, shape).await?;
    let call = (WriteOperation::ChangeHomeTemplate, "PATCH", TEMPLATE);
    let keyed = (key, call, Some(&body));
    mutate(&state, &caller, &namespace, keyed, async |write| {
        let home = change_home_template(write, &caller, &namespace, &body.template).await?;
        Ok((StatusCode::OK, Some(home)))
    })
    .await
}

#[utoipa::path(
    post, path = "/v1/namespaces/{namespace}/home/layout/restore", operation_id = "restore_home_layout",
    extensions(("x-internal" = json!(true))),
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("Idempotency-Key" = Option<String>, Header)),
    responses(
        (status = 200, body = WriteResult<Home>),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn restore<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(namespace): ApiPath<String>,
    key: Option<IdempotencyKey>,
) -> Result<Response, ApiProblem> {
    let call = (WriteOperation::RestoreHomeLayout, "POST", RESTORE);
    mutate(
        &state,
        &caller,
        &namespace,
        (key, call, None::<&()>),
        async |write| {
            let home = restore_home_layout(write, &caller, &namespace).await?;
            Ok((StatusCode::OK, Some(home)))
        },
    )
    .await
}

#[utoipa::path(
    patch, path = "/v1/namespaces/{namespace}/home/pins", operation_id = "change_home_pins",
    extensions(("x-internal" = json!(true))),
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("Idempotency-Key" = Option<String>, Header)),
    request_body = PinChange,
    responses(
        (status = 200, body = WriteResult<Home>),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "home.too_many_pins", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn pins<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(namespace): ApiPath<String>,
    key: Option<IdempotencyKey>,
    request: Request,
) -> Result<Response, ApiProblem> {
    let shape = message!(messages, "web-api-validation-failed-home-pins-body");
    let body: PinChange = body(&state, &caller, request, shape).await?;
    let call = (WriteOperation::ChangeHomePins, "PATCH", PINS);
    let keyed = (key, call, Some(&body));
    mutate(&state, &caller, &namespace, keyed, async |write| {
        let home = change_home_pins(write, &caller, &namespace, body.clone()).await?;
        Ok((StatusCode::OK, Some(home)))
    })
    .await
}

#[utoipa::path(
    post, path = "/v1/namespaces/{namespace}/home/opens", operation_id = "add_home_open",
    extensions(("x-internal" = json!(true))),
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("Idempotency-Key" = Option<String>, Header)),
    request_body = OpenBody,
    responses(
        (status = 200, body = OutcomeResponse),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn open<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(namespace): ApiPath<String>,
    key: Option<IdempotencyKey>,
    request: Request,
) -> Result<Response, ApiProblem> {
    let shape = message!(messages, "web-api-validation-failed-home-open-body");
    let body: OpenBody = body(&state, &caller, request, shape).await?;
    let call = (WriteOperation::AddHomeOpen, "POST", OPENS);
    let keyed = (key, call, Some(&body));
    mutate(&state, &caller, &namespace, keyed, async |write| {
        add_home_open(write, &caller, &namespace, &body.kind).await?;
        Ok((StatusCode::OK, None))
    })
    .await
}

#[utoipa::path(
    post, path = "/v1/namespaces/{namespace}/home/suggestions/{suggestion}/hide",
    operation_id = "hide_home_suggestion",
    extensions(("x-internal" = json!(true))),
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"), ("suggestion" = String, Path),
        ("Idempotency-Key" = Option<String>, Header),
    ),
    responses(
        (status = 200, body = OutcomeResponse),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn hide<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(path): ApiPath<HidePath>,
    key: Option<IdempotencyKey>,
) -> Result<Response, ApiProblem> {
    let call = (WriteOperation::HideHomeSuggestion, "POST", HIDE);
    let keyed = (key, call, Some(&path.suggestion));
    mutate(&state, &caller, &path.namespace, keyed, async |write| {
        hide_home_suggestion(write, &caller, &path.namespace, &path.suggestion).await?;
        Ok((StatusCode::OK, None))
    })
    .await
}

/// Refuses the surface and the caller before reading the body.
async fn body<S: WebApiState, T: DeserializeOwned>(
    state: &S,
    caller: &Caller,
    request: Request,
    message: impl Into<Message>,
) -> Result<T, ApiProblem> {
    require_home(state.library(), caller)?;
    let ApiJson(value) = ApiJson::<Value>::from_request(request, state).await?;
    serde_json::from_value(value).map_err(|_| ApiProblem::invalid("body", "invalid", message))
}

/// Runs one keyed Home write; a repeat answers with Home as it stands.
async fn mutate<S: WebApiState>(
    state: &S,
    caller: &Caller,
    namespace: &str,
    (key, (operation, method, route), payload): (
        Option<IdempotencyKey>,
        (WriteOperation, &'static str, &'static str),
        Option<&(impl Serialize + Sync)>,
    ),
    apply: impl AsyncFnOnce(&mut Write<'_>) -> Result<(StatusCode, Option<Home>), ApiProblem> + Clone,
) -> Result<Response, ApiProblem> {
    let library = state.library();
    require_home(library, caller)?;
    let keyed = keyed_write(caller, key, (method, route, Vec::new()), payload)?;
    let call = WriteCall {
        caller,
        keyed: keyed.as_ref(),
        operation,
        target: CallTarget::None,
    };
    let written = write_once(library, call, async |write| {
        let (status, home) = apply(write).await?;
        let outcome = RecordedOutcome::builder()
            .status(status.as_u16())
            .result_ids(Vec::new())
            .build();
        Ok::<_, ApiProblem>(((status, home), outcome))
    })
    .await?;
    let (status, home) = match written {
        Written::First(written) => {
            state.drain_live_bus().await;
            written
        }
        Written::Repeated(outcome) => {
            let status = StatusCode::from_u16(outcome.status).map_err(anyhow::Error::from)?;
            // The read also refuses another namespace and a person since removed.
            let home = get_home_layout(library, caller, namespace).await?;
            let answers = !matches!(
                operation,
                WriteOperation::AddHomeOpen | WriteOperation::HideHomeSuggestion
            );
            (status, answers.then_some(home))
        }
    };
    Ok(match home {
        Some(result) => {
            let body: WriteResult<Home> = WriteResult::builder()
                .outcome(WriteOutcome::Done)
                .result(result)
                .build();
            (status, Json(body)).into_response()
        }
        None => (status, Json(OutcomeResponse::done())).into_response(),
    })
}
