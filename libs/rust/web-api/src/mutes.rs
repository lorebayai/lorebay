use axum::extract::{FromRequest, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get};
use axum::{Json, Router};
use lorebay_core::{
    CallTarget, FeedMute, FeedPosition, MuteInput, TargetKind, WriteCall, WriteOperation, Written,
    add_mute, list_mutes, prepare_mute_remove, remove_mute, replay_mute, replay_mute_remove,
    require_mutes_released, write_once,
};
use lorebay_http::{
    IdempotencyKey, OutcomeResponse, Page, PageQuery, RecordedOutcome, WriteResult,
    idempotency_layer,
};
use lorebay_messages::message;
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::extract::{ApiJson, ApiPath};
use crate::feed::feed_problem;
use crate::idempotency::keyed_write;
use crate::problems::ApiProblem;
use crate::{ApiCaller, WebApiState, messages};

const MUTES_ROUTE: &str = "/namespaces/{namespace}/feed/mutes";
const MUTE_ROUTE: &str = "/namespaces/{namespace}/feed/mutes/{mute}";

/// Mounts namespace Feed mute routes under the host's API prefix.
pub fn mute_routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(MUTES_ROUTE, get(list::<S>).post(add::<S>))
        .route(MUTE_ROUTE, delete(remove::<S>))
        .route_layer(idempotency_layer())
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MutePath {
    namespace: String,
    mute: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AddMuteRequest {
    #[builder(default = None)]
    #[schema(value_type = Option<String>, format = "uuid")]
    pub agent: Option<Uuid>,
    #[builder(default = None)]
    #[schema(value_type = Option<String>, format = "uuid")]
    pub goal: Option<Uuid>,
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/feed/mutes",
    operation_id = "list_mutes",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        PageQuery,
    ),
    responses(
        (status = 200, body = Page<FeedMute>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String))),
        (status = 403, description = "caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn list<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(namespace): ApiPath<String>,
    query: PageQuery,
) -> Result<Json<Page<FeedMute>>, ApiProblem> {
    let position = FeedPosition {
        limit: Some(usize::from(query.limit())),
        cursor: query.cursor().map(str::to_owned),
        ..Default::default()
    };
    let page = list_mutes(state.library(), &caller, &namespace, position)
        .await
        .map_err(feed_problem)?;
    Ok(Json(
        Page::builder()
            .items(page.items)
            .next_cursor(page.next_cursor)
            .build(),
    ))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/feed/mutes",
    operation_id = "add_mute",
    request_body = AddMuteRequest,
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("Idempotency-Key" = Option<String>, Header, description = "A UUIDv7 for this write"),
    ),
    responses(
        (status = 200, description = "Already muted", body = WriteResult<FeedMute>),
        (status = 201, description = "Muted", body = WriteResult<FeedMute>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String))),
        (status = 403, description = "caller.person_only; token.read_only; token.space_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "mutes.too_many", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn add<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(namespace): ApiPath<String>,
    key: Option<IdempotencyKey>,
    request: Request,
) -> Result<Response, ApiProblem> {
    let library = state.library();
    require_mutes_released(library).map_err(feed_problem)?;
    let ApiJson(value) = ApiJson::<Value>::from_request(request, &state).await?;
    let body: AddMuteRequest = serde_json::from_value(value).map_err(|_| {
        ApiProblem::invalid(
            "target",
            "invalid",
            message!(messages, "web-api-validation-failed-mutes-body"),
        )
    })?;
    let keyed = keyed_write(&caller, key, ("POST", MUTES_ROUTE, Vec::new()), Some(&body))?;
    let goal_str = body.goal.map(|id| id.to_string());
    let target = match (body.agent, goal_str.as_deref()) {
        (None, Some(goal)) => CallTarget::Object(TargetKind::Goal, goal),
        _ => CallTarget::None,
    };
    let input = MuteInput {
        agent: body.agent,
        goal: body.goal,
    };
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::AddMute,
        target,
    };
    let written = write_once(library, call, async |write| {
        let (created, mute) = add_mute(write, &caller, &namespace, input)
            .await
            .map_err(feed_problem)?;
        let status = if created {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        };
        let outcome = RecordedOutcome::builder()
            .status(status.as_u16())
            .result_ids(vec![mute.id])
            .build();
        Ok::<_, ApiProblem>(((status, mute), outcome))
    })
    .await?;
    add_response(&state, &caller, &namespace, written).await
}

async fn add_response<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    namespace: &str,
    written: Written<(StatusCode, FeedMute)>,
) -> Result<Response, ApiProblem> {
    let (status, mute) = match written {
        Written::First((status, mute)) => {
            if status == StatusCode::CREATED {
                state.drain_live_bus().await;
            }
            (status, mute)
        }
        Written::Repeated(outcome) => {
            let status = StatusCode::from_u16(outcome.status).map_err(anyhow::Error::from)?;
            let id = outcome
                .result_ids
                .first()
                .copied()
                .ok_or_else(|| anyhow::anyhow!("Missing mute id in recorded outcome"))?;
            let mute = replay_mute(state.library(), caller, namespace, id)
                .await
                .map_err(feed_problem)?;
            (status, mute)
        }
    };
    Ok((status, Json(WriteResult::done(mute))).into_response())
}

#[utoipa::path(
    delete,
    path = "/v1/namespaces/{namespace}/feed/mutes/{mute}",
    operation_id = "remove_mute",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("mute" = String, Path, description = "The mute's ID"),
        ("Idempotency-Key" = Option<String>, Header, description = "A UUIDv7 for this write"),
    ),
    responses(
        (status = 200, body = OutcomeResponse),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String))),
        (status = 403, description = "caller.person_only; token.read_only; token.space_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn remove<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(path): ApiPath<MutePath>,
    key: Option<IdempotencyKey>,
) -> Result<Json<OutcomeResponse>, ApiProblem> {
    let library = state.library();
    require_mutes_released(library).map_err(feed_problem)?;
    let ids = Uuid::parse_str(&path.mute).ok().into_iter().collect();
    let keyed = keyed_write(&caller, key, ("DELETE", MUTE_ROUTE, ids), None::<&()>)?;
    let goal_target = prepare_mute_remove(
        library,
        &caller,
        &path.namespace,
        &path.mute,
        keyed.as_ref(),
    )
    .await
    .map_err(feed_problem)?;
    let goal_str = goal_target.map(|id| id.to_string());
    let target = match goal_str.as_deref() {
        Some(goal) => CallTarget::Object(TargetKind::Goal, goal),
        None => CallTarget::None,
    };
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::RemoveMute,
        target,
    };
    let written = write_once(library, call, async |write| {
        remove_mute(write, &caller, &path.namespace, &path.mute)
            .await
            .map_err(feed_problem)?;
        let outcome = RecordedOutcome::builder()
            .status(StatusCode::OK.as_u16())
            .result_ids(goal_target.into_iter().collect::<Vec<_>>())
            .build();
        Ok::<_, ApiProblem>(((), outcome))
    })
    .await?;
    match written {
        Written::First(()) => state.drain_live_bus().await,
        Written::Repeated(_) => replay_mute_remove(library, &caller, &path.namespace)
            .await
            .map_err(feed_problem)?,
    }
    Ok(Json(OutcomeResponse::done()))
}
