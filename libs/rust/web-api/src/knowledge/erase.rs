use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, FromRequest, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use lorebay_core::{
    CallOperation, CallTarget, Caller, EraseKnowledgeInput, KnowledgeError, WriteCall,
    WriteOperation, erase_knowledge, find_matching_repeat, read_space,
    resolve_readable_knowledge_target_id, write_once,
};
use lorebay_http::{
    HttpLimits, IdempotencyKey, RecordedOutcome, WriteOutcome, malformed, payload_too_large,
};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use serde_json::json;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{EntryPath, PreparedInput, suffix_pair};
use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::idempotency::keyed_write;
use crate::person_requests_actions::ask_for_change;
use crate::problems::ApiProblem;

const ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/history";

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct EraseKnowledgeRequest {
    #[serde(default)]
    confirm: bool,
    name: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct EraseKnowledgeResponse {
    outcome: WriteOutcome,
}

#[utoipa::path(
    delete, path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/history",
    operation_id = "erase_knowledge",
    params(("namespace" = String, Path), ("space" = String, Path), ("entry" = String, Path), ("Idempotency-Key" = Option<String>, Header)),
    request_body = EraseKnowledgeRequest,
    responses(
        (status = 200, body = EraseKnowledgeResponse),
        (status = 202, description = "Agent's Approval is waiting for its Owner"),
        (status = 403, description = "access.role_not_allowed; caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed with preview; knowledge.confirm_mismatch; idempotency.key_reused", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn erase<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<EraseKnowledgeRequest>,
) -> Result<Response, ApiProblem> {
    let target = path.target()?;
    let (space, ids) = target_ids(&state, &caller, &path).await?;
    if caller.is_agent() {
        return ask_for_change(
            state.library(),
            &caller,
            ("DELETE", Some(&space), key, ROUTE),
            ids.clone(),
            (
                "erase_knowledge",
                json!({"entry":ids[1],"name":request.name}),
            ),
        )
        .await
        .map_err(Into::into);
    }
    let keyed = keyed_write(
        &caller,
        key,
        ("DELETE", ROUTE, ids),
        Some(&(&path.entry, &request)),
    )?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::EraseKnowledge,
        target: CallTarget::Space(&space),
    };
    write_once(state.library(), call, async |write| {
        let entry_id = erase_knowledge(
            write,
            &caller,
            &space,
            EraseKnowledgeInput {
                target: target.clone(),
                confirm: request.confirm,
                name: request.name.clone(),
            },
        )
        .await?;
        Ok::<_, ApiProblem>((
            (),
            RecordedOutcome {
                status: 200,
                result_ids: Vec::new(),
                erasure_entry_id: Some(entry_id),
            },
        ))
    })
    .await?;
    Ok(Json(EraseKnowledgeResponse {
        outcome: WriteOutcome::Done,
    })
    .into_response())
}

pub(super) async fn prepare_repeat<S: WebApiState>(
    state: &S,
    caller: &Caller,
    (path, key): (&EntryPath, Option<IdempotencyKey>),
    prepared: PreparedInput,
) -> Result<(PreparedInput, Option<EntryPath>), ApiProblem> {
    let PreparedInput::RemoveOrErase(request) = prepared else {
        return Ok((prepared, None));
    };
    let Some(key) = key.filter(|_| !caller.is_agent()) else {
        return Ok((PreparedInput::RemoveOrErase(request), None));
    };
    let Some((prefix, _)) = suffix_pair(&path.entry) else {
        return Ok((PreparedInput::RemoveOrErase(request), None));
    };
    let path = EntryPath {
        space: path.space.clone(),
        entry: prefix.to_owned(),
    };
    let mut request = request;
    let limit = HttpLimits::of(request.extensions()).body_limit;
    DefaultBodyLimit::max(limit).apply(&mut request);
    let (parts, body) = request.into_parts();
    let bytes = Bytes::from_request(Request::from_parts(parts.clone(), body), state)
        .await
        .map_err(|error| {
            ApiProblem::from(if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
                payload_too_large(limit)
            } else {
                malformed()
            })
        })?;
    let repeat = matches_repeat(state, caller, (&path, key), &bytes).await?;
    let prepared = PreparedInput::RemoveOrErase(Request::from_parts(parts, Body::from(bytes)));
    Ok((prepared, repeat.then_some(path)))
}

async fn matches_repeat<S: WebApiState>(
    state: &S,
    caller: &Caller,
    (path, key): (&EntryPath, IdempotencyKey),
    bytes: &[u8],
) -> Result<bool, ApiProblem> {
    let Ok(request) = serde_json::from_slice::<EraseKnowledgeRequest>(bytes) else {
        return Ok(false);
    };
    let (_, ids) = target_ids(state, caller, path).await?;
    let candidate = keyed_write(
        caller,
        Some(key),
        ("DELETE", ROUTE, ids),
        Some(&(&path.entry, &request)),
    )?;
    Ok(find_matching_repeat::<ApiProblem>(
        state.library(),
        &candidate.into_iter().collect::<Vec<_>>(),
    )
    .await?
    .is_some())
}

async fn target_ids<S: WebApiState>(
    state: &S,
    caller: &Caller,
    path: &EntryPath,
) -> Result<(String, Vec<Uuid>), ApiProblem> {
    let target = path.target()?;
    let space = read_space(state.library(), caller, &path.space).await?.id;
    if !caller.is_agent() {
        let id = Uuid::parse_str(&space).map_err(anyhow::Error::from)?;
        return Ok((space, vec![id]));
    }
    let entry_id = match Uuid::parse_str(&path.entry) {
        Ok(id) => id,
        Err(_) => resolve_readable_knowledge_target_id(
            state.library(),
            caller,
            &space,
            CallOperation::Write(WriteOperation::AskApproval),
            &target,
        )
        .await?
        .ok_or(KnowledgeError::NotFound)?,
    };
    let ids = vec![
        Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
        entry_id,
    ];
    Ok((space, ids))
}
