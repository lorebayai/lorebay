use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use futures_util::{StreamExt, stream};
use lorebay_core::{
    AgentFileName, AttachFindingInput, AttachedFindingFile, CallTarget, Caller, CompletedUpload,
    FileAt, FindingFileCheck, FindingStartResult, GoalVerdict, NewFinding, NewGoalReading,
    PursuitTarget, RecordedFinding, StorePart, StoreReport, TargetKind, WriteCall, WriteOperation,
    Written, complete_upload, prepare_agent_file_report, put_agent_file_part,
    read_finding_or_store, start_finding_file, store_start_upload_refusal, write_once,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome, WriteResult};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::keyed_goal_path;
use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::files::start::{StoreAnswer, decode_inline_content};
use crate::idempotency::keyed_write;
use crate::messages;
use crate::problems::ApiProblem;

pub(super) const FINDINGS_ROUTE: &str =
    "/namespaces/{namespace}/spaces/{space}/goals/{goal}/checks/{check}/findings";

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CheckPath {
    /// The containing space, with its current slug.
    space: String,
    /// The goal's key or ID.
    goal: String,
    /// The check's key or ID.
    check: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct FindingFileRequest {
    /// File name as requested, at most 255 bytes.
    name: String,
    /// Declared size in bytes, up to the server's configured `largest_file`. Required without `content`.
    size: Option<u64>,
    /// Inline file content (`utf-8` or `base64`), up to the server's configured `inline_upload`.
    content: Option<String>,
    /// Encoding of `content`: `utf-8` or `base64`.
    encoding: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct FindingRequest {
    /// A pass or a fail, on a pass/fail or judgment check.
    verdict: Option<GoalVerdict>,
    /// A measurement, on a target check, in place of a verdict.
    reading: Option<NewGoalReading>,
    /// An `http` or `https` link of at most 2,048 bytes by default; a server may set another.
    evidence: Option<String>,
    /// From a person only; at most 2,000 characters by default, and a server may set another.
    note: Option<String>,
    /// An attached evidence file, from a person only.
    file: Option<FindingFileRequest>,
    /// The terms version the author read; required from a person.
    wording_version: Option<i64>,
}

#[derive(Serialize, ToSchema)]
#[serde(untagged)]
enum FindingOrStoreAnswer {
    Finding(Box<WriteResult<RecordedFinding>>),
    Store(Box<StoreAnswer>),
}

impl From<&FindingRequest> for NewFinding {
    fn from(value: &FindingRequest) -> Self {
        Self {
            verdict: value.verdict,
            reading: value.reading.clone(),
            evidence: value.evidence.clone(),
            note: value.note.clone(),
            wording_version: value.wording_version,
        }
    }
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/checks/{check}/findings", operation_id = "add_finding", request_body = FindingRequest,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("check" = String, Path, description = "Check key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 201, body = FindingOrStoreAnswer),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "goal.check_changed; goal.not_joined; goal.not_target_check; goal.unit_mismatch; goal.state_invalid; space.held; space.archived; file.store_ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; file.too_large; file.secret_found; file.scan_unfinished; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn add<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<CheckPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<FindingRequest>,
) -> Result<Response, ApiProblem> {
    let (path, ids) = if key.is_some() {
        keyed_path(&state, &caller, path).await?
    } else {
        (path, Vec::new())
    };
    let keyed = keyed_write(&caller, key, ("POST", FINDINGS_ROUTE, ids), Some(&request))?;
    let target = if keyed.is_some() {
        CallTarget::Object(TargetKind::Goal, &path.goal)
    } else {
        CallTarget::Space(&path.space)
    };
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::AddFinding,
        target,
    };
    if keyed.is_some() {
        lorebay_core::authorize_repeat(state.library(), &caller, call.operation, target).await?;
    }
    let Some(file_req) = request.file.clone() else {
        return add_plain(&state, &caller, &path, call, NewFinding::from(&request)).await;
    };
    add_with_file(
        &state,
        &caller,
        &path,
        call,
        (NewFinding::from(&request), file_req),
    )
    .await
}

async fn add_with_file<S: WebApiState>(
    state: &S,
    caller: &Caller,
    path: &CheckPath,
    call: WriteCall<'_>,
    (finding, file_req): (NewFinding, FindingFileRequest),
) -> Result<Response, ApiProblem> {
    let (attach, content) = parse_attach_input(state, finding, file_req)?;
    let result = write_once(state.library(), call, async |write| {
        let target = PursuitTarget {
            path_space: Some(&path.space),
            goal_id: &path.goal,
        };
        let store = start_finding_file(
            write,
            state.file_streams(),
            caller,
            FindingFileCheck {
                target,
                check: &path.check,
            },
            attach.clone(),
        )
        .await?;
        let outcome = RecordedOutcome::builder()
            .status(201_u16)
            .result_ids(vec![
                Uuid::parse_str(&store.id).map_err(anyhow::Error::from)?,
            ])
            .build();
        Ok::<_, ApiProblem>((store, outcome))
    })
    .await?;
    let started = match result {
        Written::First(store) => FindingStartResult::Store(store),
        Written::Repeated(outcome) => {
            let id = outcome
                .result_ids
                .first()
                .ok_or_else(|| anyhow::anyhow!("Missing recorded store ID"))?;
            read_finding_or_store(state.library(), caller, &path.goal, *id).await?
        }
    };
    complete_finding_start(state, caller, started, content).await
}

fn parse_attach_input<S: WebApiState>(
    state: &S,
    finding: NewFinding,
    file_req: FindingFileRequest,
) -> Result<(AttachFindingInput, Option<Vec<u8>>), ApiProblem> {
    let files = state.library().settings().core.files;
    let content = decode_inline_content(
        file_req.content.as_deref(),
        file_req.encoding.as_deref(),
        (files.inline_upload, "file."),
    )?;
    if let Some(problem) = store_start_upload_refusal(state.library(), content.is_some()) {
        return Err(problem.into());
    }
    let size = content
        .as_deref()
        .map(|bytes| bytes.len() as u64)
        .or(file_req.size)
        .ok_or_else(|| {
            ApiProblem::invalid(
                "file.size",
                "required",
                lorebay_messages::message!(messages, "web-api-file-size-required"),
            )
        })?;
    let name = AgentFileName::try_from(file_req.name)
        .map_err(|error| ApiProblem::invalid("file.name", "invalid", error.message()))?;
    let attach = AttachFindingInput {
        finding,
        file: AttachedFindingFile { name, size },
    };
    Ok((attach, content))
}

async fn add_plain<S: WebApiState>(
    state: &S,
    caller: &Caller,
    path: &CheckPath,
    call: WriteCall<'_>,
    input: NewFinding,
) -> Result<Response, ApiProblem> {
    let result = write_once(state.library(), call, async |write| {
        let goal = PursuitTarget {
            path_space: Some(&path.space),
            goal_id: &path.goal,
        };
        let recorded =
            lorebay_core::add_finding(write, caller, goal, &path.check, input.clone()).await?;
        let outcome = RecordedOutcome::builder()
            .status(201_u16)
            .result_ids(vec![recorded.finding.id])
            .build();
        Ok::<_, ApiProblem>((recorded, outcome))
    })
    .await?;
    let recorded = match result {
        Written::First(recorded) => recorded,
        Written::Repeated(outcome) => {
            let id = outcome
                .result_ids
                .first()
                .ok_or_else(|| anyhow::anyhow!("Missing recorded finding ID"))?;
            lorebay_core::read_finding(state.library(), caller, &path.goal, *id).await?
        }
    };
    Ok((StatusCode::CREATED, Json(WriteResult::done(recorded))).into_response())
}

fn finding_created_response(finding: RecordedFinding) -> Response {
    let answer = FindingOrStoreAnswer::Finding(Box::new(WriteResult::done(finding)));
    (StatusCode::CREATED, Json(answer)).into_response()
}

async fn complete_finding_start<S: WebApiState>(
    state: &S,
    caller: &Caller,
    started: FindingStartResult,
    content: Option<Vec<u8>>,
) -> Result<Response, ApiProblem> {
    let store = match started {
        FindingStartResult::Finding(finding) => return Ok(finding_created_response(*finding)),
        FindingStartResult::Store(store) => store,
    };
    let Some(content) = content else {
        let answer = FindingOrStoreAnswer::Store(Box::new(StoreAnswer::try_from(store)?));
        return Ok((StatusCode::CREATED, Json(answer)).into_response());
    };
    let at = FileAt {
        space: &store.space_id,
        file: &store.file_id,
    };
    if store.received < store.declared_size {
        put_agent_file_part(
            state.library(),
            state.file_streams(),
            caller,
            StorePart {
                at: at.clone(),
                store: &store.id,
                offset: 0,
            },
            stream::iter([Ok(content.into())]).boxed(),
        )
        .await?;
    }
    let prepared = prepare_agent_file_report(
        state.library(),
        state.file_streams(),
        caller,
        StoreReport {
            at: Some(at),
            store: &store.id,
            sent: store.declared_size,
        },
    )
    .await?;
    match complete_upload(state.library(), caller, prepared).await? {
        CompletedUpload::Finding(finding) => Ok(finding_created_response(*finding)),
        CompletedUpload::Task(_) | CompletedUpload::Knowledge(_) | CompletedUpload::Staged(_) => {
            Err(anyhow::anyhow!("Expected a check finding from attachment").into())
        }
    }
}

/// A keyed call names the space, goal and check by ID, so a repeat matches however they were named.
async fn keyed_path<S: WebApiState>(
    state: &S,
    caller: &Caller,
    path: CheckPath,
) -> Result<(CheckPath, Vec<Uuid>), ApiProblem> {
    let (goal_path, mut ids) = keyed_goal_path(state, caller, &path.space, &path.goal).await?;
    // A removed check keeps its key and ID, so a repeat still answers.
    let check = match Uuid::parse_str(&path.check) {
        Ok(check) => check,
        Err(_) => {
            lorebay_core::goal_check_id(state.library(), caller, &goal_path.goal, &path.check)
                .await?
        }
    };
    ids.push(check);
    let path = CheckPath {
        space: goal_path.space,
        goal: goal_path.goal,
        check: check.to_string(),
    };
    Ok((path, ids))
}
