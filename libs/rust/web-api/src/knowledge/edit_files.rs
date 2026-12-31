use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use lorebay_core::{
    AgentFileName, AgentFileStore, CallTarget, Caller, KnowledgeChanges, KnowledgeInputError,
    KnowledgeUpload, KnowledgeWriteOutcome, MAX_NEW_FILES, NewKnowledgeEntry, NewKnowledgeFile,
    StartedAgentFile, VersionedKnowledgeTarget, WriteCall, WriteOperation, Written,
    authorize_repeat, read_space, read_started_agent_file, start_knowledge_change,
    start_knowledge_create, store_start_upload_refusal, write_once,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome, WriteOutcome};
use lorebay_messages::message;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::attach::{KnowledgeAttachResponse, finish_store};
use super::{
    ChangeRequest, CreateRequest, ENTRY_ROUTE, EntryPath, KNOWLEDGE_ROUTE, KnowledgeCreateResponse,
};
use crate::WebApiState;
use crate::files::start::{StoreAnswer, decode_inline_content};
use crate::idempotency::keyed_write;
use crate::messages;
use crate::problems::ApiProblem;
use crate::spaces::SpacePath;

type InlineBytes = Option<Vec<u8>>;

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct NewFileRequest {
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

pub(super) async fn create_with_files<S: WebApiState>(
    state: &S,
    caller: &Caller,
    path: &SpacePath,
    key: Option<IdempotencyKey>,
    request: CreateRequest,
) -> Result<Response, ApiProblem> {
    caller.person()?;
    let requested = request.files.as_deref().unwrap_or_default();
    let (files, contents) = collect_new_files(state, requested.iter().enumerate())?;
    check_inline_support(state, &contents)?;
    let input = NewKnowledgeEntry::try_from(request.clone())?;
    let space = resolve_space_for_key(state, caller, &path.space, key.is_some()).await?;
    let ids = keyed_ids(key.is_some(), &[&space])?;
    let keyed = keyed_write(caller, key, ("POST", KNOWLEDGE_ROUTE, ids), Some(&request))?;
    let call = authorize_file_call(
        state,
        caller,
        keyed.as_ref(),
        WriteOperation::CreateKnowledgeEntry,
        &space,
    )
    .await?;
    let written = write_once(state.library(), call, async |write| {
        let stores =
            start_knowledge_create(write, state.file_streams(), caller, &space, (input, files))
                .await?;
        recorded_stores(stores)
    })
    .await?;
    let started = started_stores(state, caller, written).await?;
    match complete_call_stores(state, caller, started, contents).await? {
        Ok(upload) => Ok((
            StatusCode::CREATED,
            Json(KnowledgeCreateResponse::try_from(upload)?),
        )
            .into_response()),
        Err(stores) => Ok((
            StatusCode::CREATED,
            Json(KnowledgeCreateResponse::Stores(StoresResponse {
                outcome: WriteOutcome::Done,
                stores,
            })),
        )
            .into_response()),
    }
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
    check_inline_support(state, &contents)?;
    let target = VersionedKnowledgeTarget::new(path.target()?, request.version)?;
    let changes = KnowledgeChanges::try_from(request.clone())?;
    let space = resolve_space_for_key(state, caller, &path.space, key.is_some()).await?;
    let ids = keyed_ids(key.is_some(), &[&space, &path.entry])?;
    let keyed = keyed_write(caller, key, ("PATCH", ENTRY_ROUTE, ids), Some(&request))?;
    let call = authorize_file_call(
        state,
        caller,
        keyed.as_ref(),
        WriteOperation::ChangeKnowledgeEntry,
        &space,
    )
    .await?;
    let written = write_once(state.library(), call, async |write| {
        let stores = start_knowledge_change(
            write,
            state.file_streams(),
            caller,
            &space,
            (target, changes, files),
        )
        .await?;
        recorded_stores(stores)
    })
    .await?;
    let started = started_stores(state, caller, written).await?;
    match complete_call_stores(state, caller, started, contents).await? {
        Ok(upload) => {
            let status = match &upload.outcome {
                KnowledgeWriteOutcome::Direct(_) => StatusCode::OK,
                KnowledgeWriteOutcome::Proposed(_) => StatusCode::CREATED,
            };
            Ok((
                status,
                Json(EditFilesAnswer::Attached(Box::new(upload.try_into()?))),
            )
                .into_response())
        }
        Err(stores) => Ok((
            StatusCode::CREATED,
            Json(EditFilesAnswer::Stores(StoresResponse {
                outcome: WriteOutcome::Done,
                stores,
            })),
        )
            .into_response()),
    }
}

fn check_inline_support<S: WebApiState>(
    state: &S,
    contents: &[InlineBytes],
) -> Result<(), ApiProblem> {
    if let Some(problem) =
        store_start_upload_refusal(state.library(), contents.iter().all(Option::is_some))
    {
        return Err(problem.into());
    }
    Ok(())
}

fn keyed_ids(keyed: bool, raw: &[&str]) -> Result<Vec<Uuid>, ApiProblem> {
    if !keyed {
        return Ok(Vec::new());
    }
    raw.iter()
        .map(|id| Uuid::parse_str(id))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| anyhow::Error::from(error).into())
}

async fn authorize_file_call<'a, S: WebApiState>(
    state: &S,
    caller: &'a Caller,
    keyed: Option<&'a lorebay_http::KeyedWrite>,
    operation: WriteOperation,
    space: &'a str,
) -> Result<WriteCall<'a>, ApiProblem> {
    let call = WriteCall {
        caller,
        keyed,
        operation,
        target: CallTarget::Space(space),
    };
    if keyed.is_some() {
        authorize_repeat(state.library(), caller, call.operation, call.target).await?;
    }
    Ok(call)
}

async fn resolve_space_for_key<S: WebApiState>(
    state: &S,
    caller: &Caller,
    space: &str,
    keyed: bool,
) -> Result<String, ApiProblem> {
    if keyed {
        Ok(read_space(state.library(), caller, space).await?.id)
    } else {
        Ok(space.to_owned())
    }
}

fn recorded_stores(
    stores: Vec<AgentFileStore>,
) -> Result<(Vec<AgentFileStore>, RecordedOutcome), ApiProblem> {
    let ids = stores
        .iter()
        .map(|store| Uuid::parse_str(&store.id))
        .collect::<Result<Vec<_>, _>>()
        .map_err(anyhow::Error::from)?;
    Ok((
        stores,
        RecordedOutcome::builder()
            .status(201_u16)
            .result_ids(ids)
            .build(),
    ))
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
    collect_new_files(
        state,
        items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| match item {
                FileItem::New(file) => Some((index, file)),
                FileItem::Kept(_) => None,
            }),
    )
}

fn collect_new_files<'a, S: WebApiState>(
    state: &S,
    items: impl Iterator<Item = (usize, &'a NewFileRequest)>,
) -> Result<(Vec<NewKnowledgeFile>, Vec<InlineBytes>), ApiProblem> {
    let items: Vec<_> = items.collect();
    if items.len() > MAX_NEW_FILES {
        return Err(KnowledgeInputError::TooManyFiles.into());
    }
    items
        .into_iter()
        .map(|(index, file)| new_file_input(state, file, &format!("files[{index}].")))
        .collect::<Result<Vec<_>, _>>()
        .map(|pairs| pairs.into_iter().unzip())
}

async fn complete_call_stores<S: WebApiState>(
    state: &S,
    caller: &Caller,
    stores: Vec<StartedAgentFile>,
    contents: Vec<InlineBytes>,
) -> Result<Result<KnowledgeUpload, Vec<StoreAnswer>>, ApiProblem> {
    let mut answers = Vec::new();
    for (store, content) in stores.into_iter().zip(contents) {
        match finish_store(state, caller, store, content).await? {
            StartedAgentFile::Knowledge(upload) => return Ok(Ok(*upload)),
            StartedAgentFile::Open(store) | StartedAgentFile::Staged(store) => {
                answers.push(store.try_into()?)
            }
            _ => return Err(anyhow::anyhow!("Expected Knowledge file stores").into()),
        }
    }
    Ok(Err(answers))
}
