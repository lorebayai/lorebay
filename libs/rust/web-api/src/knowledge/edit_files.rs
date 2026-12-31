use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use lorebay_core::{
    AgentFileName, AgentFileStore, CallTarget, Caller, KnowledgeChanges, KnowledgeInputError,
    KnowledgeWriteOutcome, MAX_NEW_FILES, NewKnowledgeFile, StartedAgentFile,
    VersionedKnowledgeTarget, WriteCall, WriteOperation, Written, authorize_repeat, read_space,
    read_started_agent_file, start_knowledge_change, store_start_upload_refusal, write_once,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome, WriteOutcome};
use lorebay_messages::message;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::attach::{KnowledgeAttachResponse, finish_store};
use super::{ChangeRequest, ENTRY_ROUTE, EntryPath};
use crate::WebApiState;
use crate::files::start::{StoreAnswer, decode_inline_content};
use crate::idempotency::keyed_write;
use crate::messages;
use crate::problems::ApiProblem;

type InlineBytes = Option<Vec<u8>>;

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(super) struct NewFileRequest {
    name: String,
    size: Option<u64>,
    content: Option<String>,
    encoding: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
#[serde(untagged)]
pub(super) enum FileItem {
    Kept(String),
    New(NewFileRequest),
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct StoresResponse {
    outcome: WriteOutcome,
    stores: Vec<StoreAnswer>,
}

#[derive(Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum EditFilesAnswer {
    Attached(Box<KnowledgeAttachResponse>),
    Stores(StoresResponse),
}

fn new_file_input<S: WebApiState>(
    state: &S,
    request: &NewFileRequest,
    prefix: &str,
) -> Result<(NewKnowledgeFile, InlineBytes), ApiProblem> {
    let content = decode_inline_content(
        request.content.as_deref(),
        request.encoding.as_deref(),
        (state.library().settings().core.files.inline_upload, prefix),
    )?;
    let size = content
        .as_ref()
        .map(|bytes| bytes.len() as u64)
        .or(request.size)
        .ok_or_else(|| {
            ApiProblem::invalid(
                &format!("{prefix}size"),
                "required",
                message!(messages, "web-api-file-size-required"),
            )
        })?;
    let name = AgentFileName::try_from(request.name.clone()).map_err(|error| {
        ApiProblem::invalid(&format!("{prefix}name"), "invalid", error.message())
    })?;
    Ok((NewKnowledgeFile { name, size }, content))
}

pub(super) async fn change_with_files<S: WebApiState>(
    state: &S,
    caller: &Caller,
    path: &EntryPath,
    key: Option<IdempotencyKey>,
    request: ChangeRequest,
) -> Result<Response, ApiProblem> {
    caller.person()?;
    let (files, contents) = file_inputs(state, &request)?;
    if let Some(problem) =
        store_start_upload_refusal(state.library(), contents.iter().all(Option::is_some))
    {
        return Err(problem.into());
    }
    let target = VersionedKnowledgeTarget::new(path.target()?, request.version)?;
    let changes = KnowledgeChanges::try_from(request.clone())?;
    let space = if key.is_some() {
        read_space(state.library(), caller, &path.space).await?.id
    } else {
        path.space.clone()
    };
    let ids = if key.is_some() {
        [&space, &path.entry]
            .into_iter()
            .map(|id| Uuid::parse_str(id))
            .collect::<Result<Vec<_>, _>>()
            .map_err(anyhow::Error::from)?
    } else {
        Vec::new()
    };
    let keyed = keyed_write(caller, key, ("PATCH", ENTRY_ROUTE, ids), Some(&request))?;
    let call = WriteCall {
        caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::ChangeKnowledgeEntry,
        target: CallTarget::Space(&space),
    };
    if keyed.is_some() {
        authorize_repeat(state.library(), caller, call.operation, call.target).await?;
    }
    let written = write_once(state.library(), call, async |write| {
        let stores = start_knowledge_change(
            write,
            state.file_streams(),
            caller,
            &space,
            (target, changes, files),
        )
        .await?;
        let ids = stores
            .iter()
            .map(|store| Uuid::parse_str(&store.id))
            .collect::<Result<Vec<_>, _>>()
            .map_err(anyhow::Error::from)?;
        Ok::<_, ApiProblem>((
            stores,
            RecordedOutcome::builder()
                .status(201_u16)
                .result_ids(ids)
                .build(),
        ))
    })
    .await?;
    let started = started_stores(state, caller, written).await?;
    finish_call(state, caller, started, contents).await
}

async fn started_stores<S: WebApiState>(
    state: &S,
    caller: &Caller,
    written: Written<Vec<AgentFileStore>>,
) -> Result<Vec<StartedAgentFile>, ApiProblem> {
    Ok(match written {
        Written::First(stores) => stores.into_iter().map(StartedAgentFile::Open).collect(),
        Written::Repeated(recorded) => {
            let mut stores = Vec::new();
            for id in recorded.result_ids {
                stores
                    .push(read_started_agent_file(state.library(), caller, &id.to_string()).await?);
            }
            stores
        }
    })
}

fn file_inputs<S: WebApiState>(
    state: &S,
    request: &ChangeRequest,
) -> Result<(Vec<NewKnowledgeFile>, Vec<InlineBytes>), ApiProblem> {
    let items = request.files.as_deref().unwrap_or_default();
    if items
        .iter()
        .filter(|item| matches!(item, FileItem::New(_)))
        .count()
        > MAX_NEW_FILES
    {
        return Err(KnowledgeInputError::TooManyFiles.into());
    }
    items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| match item {
            FileItem::New(file) => Some(new_file_input(state, file, &format!("files[{index}]."))),
            FileItem::Kept(_) => None,
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|pairs| pairs.into_iter().unzip())
}

async fn finish_call<S: WebApiState>(
    state: &S,
    caller: &Caller,
    stores: Vec<StartedAgentFile>,
    contents: Vec<InlineBytes>,
) -> Result<Response, ApiProblem> {
    let mut answers = Vec::new();
    for (store, content) in stores.into_iter().zip(contents) {
        match finish_store(state, caller, store, content).await? {
            StartedAgentFile::Knowledge(upload) => {
                let status = match &upload.outcome {
                    KnowledgeWriteOutcome::Direct(_) => StatusCode::OK,
                    KnowledgeWriteOutcome::Proposed(_) => StatusCode::CREATED,
                };
                return Ok((
                    status,
                    Json(EditFilesAnswer::Attached(Box::new((*upload).try_into()?))),
                )
                    .into_response());
            }
            StartedAgentFile::Open(store) | StartedAgentFile::Staged(store) => {
                answers.push(store.try_into()?)
            }
            _ => return Err(anyhow::anyhow!("Expected Knowledge edit stores").into()),
        }
    }
    Ok((
        StatusCode::CREATED,
        Json(EditFilesAnswer::Stores(StoresResponse {
            outcome: WriteOutcome::Done,
            stores: answers,
        })),
    )
        .into_response())
}
