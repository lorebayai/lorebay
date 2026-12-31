use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use futures_util::{StreamExt, stream};
use lorebay_core::{
    AgentFileName, AttachKnowledgeInput, CallTarget, Caller, CompletedUpload, FileAt,
    KnowledgeUpload, KnowledgeWriteOutcome, StartedAgentFile, StorePart, StoreReport,
    VersionedKnowledgeTarget, WriteCall, WriteOperation, Written, authorize_repeat,
    complete_upload, prepare_agent_file_report, put_agent_file_part, read_space,
    read_started_agent_file, start_knowledge_file, store_start_upload_refusal, write_once,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome};
use lorebay_messages::message;
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::proposals::KnowledgeProposalEntryFileResponse;
use super::{EntryPath, KnowledgeWriteResponse};
use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::files::start::{StoreAnswer, decode_inline_content};
use crate::idempotency::keyed_write;
use crate::messages;
use crate::person_requests::SubmittedBatchResponse;
use crate::problems::ApiProblem;

const ATTACH_ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/attach";

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AttachRequest {
    version: i64,
    name: String,
    size: Option<u64>,
    content: Option<String>,
    encoding: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(untagged)]
enum AttachOutcome {
    Direct(Box<KnowledgeWriteResponse>),
    Proposed(Box<SubmittedBatchResponse>),
}

#[derive(Serialize, ToSchema)]
pub(crate) struct KnowledgeAttachResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<KnowledgeProposalEntryFileResponse>,
    #[serde(flatten)]
    result: AttachOutcome,
}

#[derive(Serialize, ToSchema)]
#[serde(untagged)]
enum AttachAnswer {
    Attached(Box<KnowledgeAttachResponse>),
    Store(Box<StoreAnswer>),
}

impl TryFrom<KnowledgeUpload> for KnowledgeAttachResponse {
    type Error = ApiProblem;

    fn try_from(upload: KnowledgeUpload) -> Result<Self, Self::Error> {
        let result =
            match upload.outcome {
                KnowledgeWriteOutcome::Direct(entry) => {
                    AttachOutcome::Direct(Box::new(entry.try_into()?))
                }
                KnowledgeWriteOutcome::Proposed(proposal) => AttachOutcome::Proposed(Box::new(
                    SubmittedBatchResponse::from_submitted(vec![*proposal])?,
                )),
            };
        Ok(Self {
            file: upload.file.map(Into::into),
            result,
        })
    }
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/attach",
    operation_id = "attach_knowledge",
    security(("bearer" = [])),
    params(("namespace" = String, Path), ("space" = String, Path), ("entry" = String, Path)),
    request_body = AttachRequest,
    responses(
        (status = 201, body = AttachAnswer),
        (status = 403, description = "access.role_not_allowed; caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.entry_removed; knowledge.version_changed; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; file.secret_found; file.scan_unfinished", body = ProblemDocument, content_type = "application/problem+json")
    )
)]
pub(crate) async fn attach<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<AttachRequest>,
) -> Result<Response, ApiProblem> {
    caller.person()?;
    let (input, content) = attachment_input(&state, &path, &request)?;
    let (space, ids) = if key.is_some() {
        let space = read_space(state.library(), &caller, &path.space).await?.id;
        let ids = [&space, &path.entry]
            .into_iter()
            .map(|id| Uuid::parse_str(id))
            .collect::<Result<Vec<_>, _>>()
            .map_err(anyhow::Error::from)?;
        (space, ids)
    } else {
        (path.space, Vec::new())
    };
    let keyed = keyed_write(&caller, key, ("POST", ATTACH_ROUTE, ids), Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::AttachKnowledge,
        target: CallTarget::Space(&space),
    };
    if keyed.is_some() {
        authorize_repeat(state.library(), &caller, call.operation, call.target).await?;
    }
    let written = write_once(state.library(), call, async |write| {
        let store =
            start_knowledge_file(write, state.file_streams(), &caller, &space, input).await?;
        let id = Uuid::parse_str(&store.id).map_err(anyhow::Error::from)?;
        Ok::<_, ApiProblem>((
            store,
            RecordedOutcome::builder()
                .status(201_u16)
                .result_ids(vec![id])
                .build(),
        ))
    })
    .await?;
    let started = match written {
        Written::First(store) => StartedAgentFile::Open(store),
        Written::Repeated(outcome) => {
            let id = outcome
                .result_ids
                .first()
                .ok_or_else(|| anyhow::anyhow!("Attachment store ID missing"))?;
            read_started_agent_file(state.library(), &caller, &id.to_string()).await?
        }
    };
    let answer = match finish_store(&state, &caller, started, content).await? {
        StartedAgentFile::Knowledge(upload) => {
            AttachAnswer::Attached(Box::new((*upload).try_into()?))
        }
        StartedAgentFile::Open(store) => AttachAnswer::Store(Box::new(store.try_into()?)),
        _ => return Err(anyhow::anyhow!("Expected a Knowledge attachment store").into()),
    };
    Ok((StatusCode::CREATED, Json(answer)).into_response())
}

fn attachment_input<S: WebApiState>(
    state: &S,
    path: &EntryPath,
    request: &AttachRequest,
) -> Result<(AttachKnowledgeInput, Option<Vec<u8>>), ApiProblem> {
    let content = decode_inline_content(
        request.content.as_deref(),
        request.encoding.as_deref(),
        (state.library().settings().core.files.inline_upload, ""),
    )?;
    if let Some(problem) = store_start_upload_refusal(state.library(), content.is_some()) {
        return Err(problem.into());
    }
    let size = content
        .as_ref()
        .map(|bytes| bytes.len() as u64)
        .or(request.size)
        .ok_or_else(|| {
            ApiProblem::invalid(
                "size",
                "required",
                message!(messages, "web-api-file-size-required"),
            )
        })?;
    let name = AgentFileName::try_from(request.name.clone())
        .map_err(|error| ApiProblem::invalid("name", "invalid", error.message()))?;
    let target = VersionedKnowledgeTarget::new(path.target()?, request.version)?;
    Ok((AttachKnowledgeInput { target, name, size }, content))
}

pub(super) async fn finish_store<S: WebApiState>(
    state: &S,
    caller: &Caller,
    started: StartedAgentFile,
    content: Option<Vec<u8>>,
) -> Result<StartedAgentFile, ApiProblem> {
    let store = match started {
        done @ (StartedAgentFile::Knowledge(_) | StartedAgentFile::Staged(_)) => return Ok(done),
        StartedAgentFile::Open(store) => store,
        _ => return Err(anyhow::anyhow!("Expected a Knowledge attachment store").into()),
    };
    let Some(content) = content else {
        return Ok(StartedAgentFile::Open(store));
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
    let report = prepare_agent_file_report(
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
    match complete_upload(state.library(), caller, report).await? {
        CompletedUpload::Knowledge(upload) => Ok(StartedAgentFile::Knowledge(upload)),
        CompletedUpload::Staged(store) => Ok(StartedAgentFile::Staged(store)),
        _ => Err(anyhow::anyhow!("Expected a Knowledge attachment").into()),
    }
}
