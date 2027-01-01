use axum::Json;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use lorebay_core::{
    CallTarget, Caller, EraseKnowledgeInput, RemovalConfirmation, WriteCall, WriteOperation,
    Written, erase_knowledge, find_matching_repeat, read_space, write_once,
};
use lorebay_http::{IdempotencyKey, KeyedWrite, RecordedOutcome, WriteOutcome};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use serde_json::json;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{EntryOperation, EntryPath, PreparedInput, suffix_pair};
use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::idempotency::keyed_write;
use crate::person_requests_actions::ask_for_change;
use crate::problems::ApiProblem;

const PROPOSAL_ROUTE: &str =
    "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/text";
const VERSION_ROUTE: &str =
    "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/versions/{version}";

const ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/history";

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct EraseKnowledgeRequest {
    #[serde(default)]
    confirm: bool,
    #[serde(default)]
    confirmation: Option<String>,
    name: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct EraseKnowledgeResponse {
    outcome: WriteOutcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    notice: Option<String>,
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
        (status = 409, description = "request.preview_changed", body = ProblemDocument, content_type = "application/problem+json"),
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
    erase_selected(state, caller, path, (key, request), None).await
}

#[utoipa::path(
    delete, path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/versions/{version}",
    operation_id = "erase_knowledge_version",
    params(("namespace" = String, Path), ("space" = String, Path), ("entry" = String, Path), ("version" = i64, Path), ("Idempotency-Key" = Option<String>, Header)),
    request_body = EraseKnowledgeRequest,
    responses(
        (status = 200, body = EraseKnowledgeResponse),
        (status = 202, description = "Agent's Approval is waiting for its Owner"),
        (status = 403, description = "access.role_not_allowed", body = ProblemDocument),
        (status = 404, description = "not_found.generic", body = ProblemDocument),
        (status = 409, description = "request.preview_changed", body = ProblemDocument),
        (status = 422, description = "validation.failed with preview; knowledge.confirm_mismatch", body = ProblemDocument),
    )
)]
pub(crate) async fn erase_version<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    (ApiPath(path), number): (ApiPath<EntryPath>, i64),
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<EraseKnowledgeRequest>,
) -> Result<Response, ApiProblem> {
    erase_selected(state, caller, path, (key, request), Some(number)).await
}

async fn erase_selected<S: WebApiState>(
    state: S,
    caller: Caller,
    path: EntryPath,
    (key, request): (Option<IdempotencyKey>, EraseKnowledgeRequest),
    version: Option<i64>,
) -> Result<Response, ApiProblem> {
    let route = if version.is_some() {
        VERSION_ROUTE
    } else {
        ROUTE
    };
    let target = path.target()?;
    let (space, ids) = target_ids(&state, &caller, &path).await?;
    perform_erase(
        &state,
        &caller,
        (space, route, ids),
        key,
        (
            arguments(&path, &request, version),
            (request.confirm, request.confirmation.clone()),
            EraseKnowledgeInput {
                version,
                target: Some(target),
                proposal: None,
                confirm: RemovalConfirmation::from_wire(
                    Some(request.confirm),
                    request.confirmation,
                ),
                name: request.name,
            },
        ),
    )
    .await
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ProposalTextPath {
    space: String,
    proposal: Uuid,
}

#[utoipa::path(
    delete, path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/text",
    operation_id = "erase_knowledge_proposal",
    params(("namespace" = String, Path), ("space" = String, Path), ("proposal" = String, Path, format = "uuid"), ("Idempotency-Key" = Option<String>, Header)),
    request_body = EraseKnowledgeRequest,
    responses(
        (status = 200, body = EraseKnowledgeResponse),
        (status = 202, description = "Agent's Approval is waiting for its Owner"),
        (status = 403, description = "access.role_not_allowed; caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.proposal_open; request.preview_changed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed with preview; knowledge.confirm_mismatch; idempotency.key_reused", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn erase_proposal<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ProposalTextPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<EraseKnowledgeRequest>,
) -> Result<Response, ApiProblem> {
    let space = read_space(state.library(), &caller, &path.space).await?.id;
    let id = Uuid::parse_str(&space).map_err(anyhow::Error::from)?;
    perform_erase(
        &state,
        &caller,
        (space, PROPOSAL_ROUTE, vec![id, path.proposal]),
        key,
        (
            json!({"proposal":path.proposal,"name":request.name}),
            (request.confirm, request.confirmation.clone()),
            EraseKnowledgeInput {
                version: None,
                target: None,
                proposal: Some(path.proposal.to_string()),
                confirm: RemovalConfirmation::from_wire(
                    Some(request.confirm),
                    request.confirmation,
                ),
                name: request.name,
            },
        ),
    )
    .await
}

async fn perform_erase<S: WebApiState>(
    state: &S,
    caller: &Caller,
    (space, route, ids): (String, &str, Vec<Uuid>),
    key: Option<IdempotencyKey>,
    (arguments, (confirm, confirmation), input): (
        serde_json::Value,
        (bool, Option<String>),
        EraseKnowledgeInput,
    ),
) -> Result<Response, ApiProblem> {
    if caller.is_agent() {
        return ask_for_change(
            state.library(),
            caller,
            ("DELETE", Some(&space), key, route),
            ids.into_iter().skip(1).collect(),
            ("erase_knowledge", arguments),
        )
        .await
        .map_err(Into::into);
    }
    // Entry and version erasure must match the request fingerprint built by prepare_repeat.
    let body = if input.proposal.is_none() {
        let request = EraseKnowledgeRequest {
            confirm,
            confirmation,
            name: input.name.clone(),
        };
        match input.version {
            Some(number) => serde_json::to_value((&arguments["entry"], number, request)),
            None => serde_json::to_value((&arguments["entry"], request)),
        }
        .map_err(anyhow::Error::from)?
    } else {
        json!((&arguments, confirm, confirmation))
    };
    let keyed = keyed_write(caller, key, ("DELETE", route, ids), Some(&body))?;
    let call = WriteCall {
        caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::EraseKnowledge,
        target: CallTarget::Space(&space),
    };
    let written = write_once(state.library(), call, async |write| {
        let erased = erase_knowledge(write, caller, &space, input.clone()).await?;
        Ok::<_, ApiProblem>((
            erased.notice.map(|notice| notice.english()),
            RecordedOutcome {
                status: 200,
                result_ids: Vec::new(),
                erasure_entry_id: Some(erased.entry_id),
            },
        ))
    })
    .await?;
    Ok(Json(EraseKnowledgeResponse {
        outcome: WriteOutcome::Done,
        notice: match written {
            Written::First(notice) => notice,
            Written::Repeated(_) => None,
        },
    })
    .into_response())
}

pub(super) async fn prepare_repeat<S: WebApiState>(
    state: &S,
    caller: &Caller,
    (path, key): (&EntryPath, Option<IdempotencyKey>),
    prepared: PreparedInput,
) -> Result<(PreparedInput, Option<EntryPath>), ApiProblem> {
    let PreparedInput::RemoveOrErase {
        erase: Ok(ApiJson(request)),
        ..
    } = &prepared
    else {
        return Ok((prepared, None));
    };
    let Some(key) = key else {
        return Ok((prepared, None));
    };
    let Some((prefix, operation)) = suffix_pair(&path.entry) else {
        return Ok((prepared, None));
    };
    let version = match operation {
        EntryOperation::Version(number) => Some(number),
        _ => None,
    };
    let route = if version.is_some() {
        VERSION_ROUTE
    } else {
        ROUTE
    };
    let path = EntryPath {
        space: path.space.clone(),
        entry: prefix.to_owned(),
    };
    let (_, ids) = target_ids(state, caller, &path).await?;
    let candidate = if caller.is_agent() {
        let body = json!({
            "operation":"erase_knowledge",
            "arguments":arguments(&path, request, version),
        });
        keyed_write(caller, Some(key), ("DELETE", route, ids), Some(&body))?
    } else {
        erasure_claim(caller, Some(key), (route, ids), (&path, request), version)?
    };
    let repeat = find_matching_repeat::<ApiProblem>(
        state.library(),
        &candidate.into_iter().collect::<Vec<_>>(),
    )
    .await?
    .is_some();
    Ok((prepared, repeat.then_some(path)))
}

async fn target_ids<S: WebApiState>(
    state: &S,
    caller: &Caller,
    path: &EntryPath,
) -> Result<(String, Vec<Uuid>), ApiProblem> {
    let space = read_space(state.library(), caller, &path.space).await?.id;
    let id = Uuid::parse_str(&space).map_err(anyhow::Error::from)?;
    Ok((space, vec![id]))
}

fn arguments(
    path: &EntryPath,
    request: &EraseKnowledgeRequest,
    version: Option<i64>,
) -> serde_json::Value {
    let mut args = json!({"entry":path.entry,"name":request.name});
    if let Some(number) = version {
        args["version"] = json!(number);
    }
    args
}

fn erasure_claim(
    caller: &Caller,
    key: Option<IdempotencyKey>,
    (route, ids): (&str, Vec<Uuid>),
    (path, request): (&EntryPath, &EraseKnowledgeRequest),
    version: Option<i64>,
) -> Result<Option<KeyedWrite>, ApiProblem> {
    match version {
        Some(number) => keyed_write(
            caller,
            key,
            ("DELETE", route, ids),
            Some(&(&path.entry, number, request)),
        ),
        None => keyed_write(
            caller,
            key,
            ("DELETE", route, ids),
            Some(&(&path.entry, request)),
        ),
    }
}
