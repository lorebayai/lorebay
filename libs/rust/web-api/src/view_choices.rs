use axum::extract::{FromRequest, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use lorebay_core::{
    CallTarget, LiveViewChange, LiveViewChoice, LiveViewMode, LiveViewZoom, TwinOrder,
    WriteCall, WriteOperation, Written, change_view_choice, get_view_choice, require_view,
    write_once,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome, WriteOutcome, idempotency_layer};
use lorebay_messages::{Message, message};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use utoipa::ToSchema;

use crate::extract::{ApiJson, ApiPath};
use crate::idempotency::keyed_write;
use crate::problems::ApiProblem;
use crate::{ApiCaller, WebApiState, messages};

const VIEW: &str = "/namespaces/{namespace}/views/{view}";

/// Mounts browser view-choice operations under the host's internal API prefix.
pub fn view_choice_routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(VIEW, get(read::<S>).patch(change::<S>))
        .route_layer(idempotency_layer())
}

#[derive(Deserialize)]
pub(crate) struct ViewPath {
    namespace: String,
    view: String,
}

#[derive(Serialize, ToSchema)]
struct ViewChoiceResponse {
    outcome: WriteOutcome,
    #[serde(flatten)]
    choice: LiveViewChoice,
}

#[utoipa::path(
    get, path = "/v1/namespaces/{namespace}/views/{view}", operation_id = "get_view_choice",
    extensions(("x-internal" = json!(true))),
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("view" = String, Path, description = "The view: live_view, knowledge_view or library_view"),
    ),
    responses(
        (status = 200, body = LiveViewChoice),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(path): ApiPath<ViewPath>,
) -> Result<Json<LiveViewChoice>, ApiProblem> {
    require_view(state.library(), &caller)?;
    check_view(&path.view)?;
    Ok(Json(
        get_view_choice(state.library(), &caller, &path.namespace).await?,
    ))
}

#[utoipa::path(
    patch, path = "/v1/namespaces/{namespace}/views/{view}", operation_id = "change_view_choice",
    extensions(("x-internal" = json!(true))),
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("view" = String, Path, description = "The view: live_view, knowledge_view or library_view"),
        ("Idempotency-Key" = Option<String>, Header),
    ),
    request_body = LiveViewChange,
    responses(
        (status = 200, body = ViewChoiceResponse),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn change<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(path): ApiPath<ViewPath>,
    key: Option<IdempotencyKey>,
    request: Request,
) -> Result<Response, ApiProblem> {
    let library = state.library();
    require_view(library, &caller)?;
    check_view(&path.view)?;
    let ApiJson(value) = ApiJson::<Value>::from_request(request, &state).await?;
    let body = parse_change(value)?;
    let keyed = keyed_write(&caller, key, ("PATCH", VIEW, Vec::new()), Some(&body))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::ChangeViewChoice,
        target: CallTarget::None,
    };
    let written = write_once(library, call, async |write| {
        let choice = change_view_choice(write, &caller, &path.namespace, body).await?;
        let outcome = RecordedOutcome::builder()
            .status(StatusCode::OK.as_u16())
            .result_ids(Vec::new())
            .build();
        Ok::<_, ApiProblem>((choice, outcome))
    })
    .await?;
    let choice = match written {
        Written::First(choice) => {
            state.drain_live_bus().await;
            choice
        }
        Written::Repeated(_) => get_view_choice(library, &caller, &path.namespace).await?,
    };
    Ok((
        StatusCode::OK,
        Json(ViewChoiceResponse {
            outcome: WriteOutcome::Done,
            choice,
        }),
    )
        .into_response())
}

fn check_view(view: &str) -> Result<(), ApiProblem> {
    match view {
        "live_view" => Ok(()),
        "knowledge_view" => Err(lorebay_http::feature_unsupported("knowledge_view").into()),
        "library_view" => Err(lorebay_http::feature_unsupported("library_view").into()),
        _ => Err(ApiProblem::invalid(
            "view",
            "invalid",
            message!(messages, "web-api-validation-failed-view"),
        )),
    }
}

fn parse_change(value: Value) -> Result<LiveViewChange, ApiProblem> {
    let Value::Object(mut fields) = value else {
        return Err(ApiProblem::invalid(
            "body",
            "invalid",
            message!(messages, "web-api-validation-failed-view-choice-body"),
        ));
    };
    let view = parse_field::<LiveViewMode>(
        &mut fields,
        "view",
        message!(messages, "web-api-validation-failed-view-choice-view"),
    )?;
    let twin_order = parse_field::<TwinOrder>(
        &mut fields,
        "twin_order",
        message!(messages, "web-api-validation-failed-view-choice-twin-order"),
    )?;
    let zoom = parse_field::<LiveViewZoom>(
        &mut fields,
        "zoom",
        message!(messages, "web-api-validation-failed-view-choice-zoom"),
    )?;
    if !fields.is_empty() {
        return Err(ApiProblem::invalid(
            "body",
            "invalid",
            message!(messages, "web-api-validation-failed-view-choice-body"),
        ));
    }
    Ok(LiveViewChange {
        view,
        twin_order,
        zoom,
    })
}

fn parse_field<T: for<'de> Deserialize<'de>>(
    fields: &mut Map<String, Value>,
    field: &'static str,
    message: Message,
) -> Result<Option<T>, ApiProblem> {
    let Some(value) = fields.remove(field) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    serde_json::from_value(value)
        .map(Some)
        .map_err(|_| ApiProblem::invalid(field, "invalid", message))
}
