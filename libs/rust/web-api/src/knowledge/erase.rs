use axum::Json;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use lorebay_core::{
    CallOperation, CallTarget, Caller, EraseKnowledgeInput, KnowledgeError, WriteCall,
    WriteOperation, authorize_repeat, erase_knowledge, read_space,
    resolve_readable_knowledge_target_id, write_once,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome, WriteOutcome};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use serde_json::json;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::EntryPath;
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
    if key.is_some() {
        authorize_repeat(
            state.library(),
            &caller,
            WriteOperation::EraseKnowledge,
            CallTarget::Space(&space),
        )
        .await?;
    }
    let keyed = keyed_write(&caller, key, ("DELETE", ROUTE, ids), Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::EraseKnowledge,
        target: CallTarget::Space(&space),
    };
    write_once(state.library(), call, async |write| {
        erase_knowledge(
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
                erasure_entry_id: None,
            },
        ))
    })
    .await?;
    Ok(Json(EraseKnowledgeResponse {
        outcome: WriteOutcome::Done,
    })
    .into_response())
}

async fn target_ids<S: WebApiState>(
    state: &S,
    caller: &Caller,
    path: &EntryPath,
) -> Result<(String, Vec<Uuid>), ApiProblem> {
    let target = path.target()?;
    let space = read_space(state.library(), caller, &path.space).await?.id;
    let ids = vec![
        Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
        Uuid::parse_str(&path.entry)
            .ok()
            .or(resolve_readable_knowledge_target_id(
                state.library(),
                caller,
                &space,
                CallOperation::Write(if caller.is_agent() {
                    WriteOperation::AskApproval
                } else {
                    WriteOperation::EraseKnowledge
                }),
                &target,
            )
            .await?)
            .ok_or(KnowledgeError::NotFound)?,
    ];
    Ok((space, ids))
}
