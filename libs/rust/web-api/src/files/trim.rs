use axum::{
    Json,
    extract::State,
    response::{IntoResponse, Response},
};
use lorebay_core::{
    AgentFileError, CallTarget, Caller, FileTrimStart, LibraryState, TrimRun, TrimStatus,
    WriteCall, WriteOperation, Written, plan_file_trim, read_file_trim, start_file_trim,
    write_once,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome, WriteResult};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use serde_json::json;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, ApiQuery, NamespaceCaller};
use crate::idempotency::{keyed_write, resolve_write_space};
use crate::person_requests::WaitingApprovalResponse;
use crate::person_requests_actions::ask_for_change;
use crate::problems::ApiProblem;

const ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/files/versions";

#[utoipa::path(get, path = "/v1/namespaces/{namespace}/spaces/{space}/files/versions/trim", operation_id = "read_file_trim",
    params(("namespace" = String, Path), ("space" = String, Path)),
    responses((status = 200, body = TrimStatus),
        (status = 401, description = "auth.unauthorized; session.ended", body = ProblemDocument,
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 403, description = "access.role_not_allowed; caller.person_only; token.control", body = ProblemDocument),
        (status = 404, description = "not_found.generic", body = ProblemDocument),
        (status = 409, description = "space.archived", body = ProblemDocument),
        (status = 500, description = "server.internal", body = ProblemDocument),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument),
        (status = 503, description = "server.timeout", body = ProblemDocument)))]
pub(crate) async fn status<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TrimPath>,
) -> Result<Json<TrimStatus>, ApiProblem> {
    Ok(Json(
        read_file_trim(state.library(), &caller, &path.space).await?,
    ))
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TrimPath {
    space: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TrimQuery {
    #[serde(default)]
    superseded: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct TrimRequest {
    #[serde(default)]
    reason: String,
    #[serde(default)]
    confirm: Option<bool>,
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    plan: Option<Uuid>,
}

#[utoipa::path(delete, path = "/v1/namespaces/{namespace}/spaces/{space}/files/versions", operation_id = "trim_file_versions",
    params(("namespace" = String, Path), ("space" = String, Path), ("superseded" = bool, Query)), request_body = TrimRequest,
    responses((status = 200, body = WriteResult<TrimRun>), (status = 202, body = WaitingApprovalResponse),
        (status = 422, description = "validation.failed; trim plan", body = ProblemDocument),
        (status = 403, description = "access.role_not_allowed", body = ProblemDocument),
        (status = 404, description = "not_found.generic", body = ProblemDocument),
        (status = 409, description = "file.trim_running; file.trim_plan_expired; space.archived", body = ProblemDocument),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument)))]
pub(crate) async fn trim<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    (ApiPath(path), ApiQuery(query)): (ApiPath<TrimPath>, ApiQuery<TrimQuery>),
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<TrimRequest>,
) -> Result<Response, ApiProblem> {
    if !query.superseded {
        return Err(AgentFileError::InvalidFilter("superseded").into());
    }
    if !state
        .library()
        .settings()
        .released
        .contains(lorebay_core::TRIM_SURFACE)
    {
        return Err(lorebay_http::feature_unsupported("trim").into());
    }
    if caller.is_agent() {
        let mut arguments = json!({"superseded": true, "reason": body.reason});
        if let Some(confirm) = body.confirm {
            arguments["confirm"] = json!(confirm);
        }
        if let Some(plan) = body.plan {
            arguments["plan"] = json!(plan);
        }
        return Ok(ask_for_change(
            state.library(),
            &caller,
            ("DELETE", Some(&path.space), key, ROUTE),
            Vec::new(),
            ("delete_file", arguments),
        )
        .await?);
    }
    if !body.confirm.unwrap_or_default() {
        let preview = state
            .library()
            .run_retrying_write(async |write| {
                plan_file_trim(write, &caller, &path.space, &body.reason).await
            })
            .await?;
        return Err(AgentFileError::TrimConfirm(Box::new(preview)).into());
    }
    start(&state, &caller, &path.space, (key, body)).await
}

async fn start<S: WebApiState>(
    state: &S,
    caller: &Caller,
    space: &str,
    (key, body): (Option<IdempotencyKey>, TrimRequest),
) -> Result<Response, ApiProblem> {
    let plan = body.plan.ok_or_else(|| {
        ApiProblem::invalid(
            "plan",
            "required",
            AgentFileError::TrimPlanExpired.message(),
        )
    })?;
    let space =
        resolve_write_space(state.library(), caller, space, WriteOperation::DeleteFile).await?;
    let document = json!({"superseded":true, "plan":plan, "reason":body.reason, "confirm":true});
    let keyed = keyed_write(
        caller,
        key,
        (
            "DELETE",
            ROUTE,
            vec![Uuid::parse_str(&space).map_err(anyhow::Error::from)?],
        ),
        Some(&document),
    )?;
    let call = WriteCall {
        caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::DeleteFile,
        target: CallTarget::Space(&space),
    };
    let input = FileTrimStart {
        plan,
        reason: body.reason,
        batch: state.library().settings().core.files.trim.batch,
    };
    let run = start_once(state.library(), call, &space, input).await?;
    Ok(Json(WriteResult::done(run)).into_response())
}

async fn start_once(
    state: &LibraryState,
    call: WriteCall<'_>,
    space: &str,
    mut input: FileTrimStart,
) -> Result<TrimRun, ApiProblem> {
    let caller = call.caller;
    let written = loop {
        let attempt = write_once(state, call.clone(), async |write| {
            let run = start_file_trim(write, caller, space, input.clone()).await?;
            Ok::<_, ApiProblem>((
                run,
                RecordedOutcome {
                    status: 200,
                    result_ids: vec![input.plan],
                    erasure_entry_id: None,
                },
            ))
        })
        .await;
        match attempt {
            Ok(written) => break written,
            Err(error) => error.retry_smaller_batch(&mut input.batch)?,
        }
    };
    let run = match written {
        Written::First(run) => run,
        Written::Repeated(_) => {
            state
                .run_write(async |write| start_file_trim(write, caller, space, input.clone()).await)
                .await?
        }
    };
    Ok(run)
}
