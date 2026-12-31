use futures_util::{StreamExt, stream};
use lorebay_core::{
    AgentFileCompleted, AgentFileError, CallTarget, Caller, FileAt, FileStreams, LibraryState,
    SpaceFileFilters, StartedAgentFile, StorePart, StoreReport, TargetKind, WriteOperation,
    complete_agent_file, get_agent_file_download, link_agent_file, list_space_files,
    list_task_files, prepare_agent_file_report, put_agent_file_part, read_agent_file,
    read_agent_file_store_size, read_linked_agent_file, read_started_agent_file, report_agent_file,
    start_agent_file_store, store_start_upload_refusal,
};
use lorebay_http::WriteResult;
use serde_json::Value;

use super::{Arguments, ToolError, page_response, target, value};
use crate::idempotency::{Written, find_repeat, first_id, record_id, recorded, write_once};

pub(super) async fn list(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let space = arguments.space_id()?;
    let options = arguments.page()?;
    if let Some(task_id) = arguments.list_files_task_id() {
        page_response(list_task_files(state, caller, &space, &task_id, options).await?)
    } else {
        page_response(
            list_space_files(state, caller, &space, options, SpaceFileFilters::default()).await?,
        )
    }
}

pub(super) async fn read(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    value(
        read_agent_file(
            state,
            streams,
            caller,
            &arguments.id("file_id")?,
            arguments.file_version(),
        )
        .await?,
    )
}

pub(super) async fn download_url(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    value(
        get_agent_file_download(
            state,
            caller,
            &arguments.string("file_id")?,
            arguments.file_version(),
        )
        .await?,
    )
}

pub(super) async fn link(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let input = arguments.new_link()?;
    let task_id = arguments.string("task_id")?;
    let call = arguments.write_call(caller, WriteOperation::LinkFile, target(&task_id));
    let outcome = match write_once(state, call, async |write| {
        let out = link_agent_file(write, caller, target(&task_id), input).await?;
        let id = record_id(&out.file.id)?;
        Ok::<_, ToolError>((out, recorded(id)))
    })
    .await?
    {
        Written::First(out) => out,
        Written::Repeated(outcome) => {
            read_linked_agent_file(state, caller, &first_id(&outcome)?.to_string()).await?
        }
    };
    value(WriteResult::done(outcome))
}

pub(super) async fn upload(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    caller.agent().map_err(AgentFileError::from)?;
    if let Some(store) = arguments.store_report()? {
        return value(complete(state, streams, caller, arguments, &store).await?);
    }
    let content = arguments.inline_content(state.settings().core.files.inline_upload)?;
    let input = arguments.new_file(content.as_ref().map(|bytes| bytes.len() as u64))?;
    if let Some(problem) = store_start_upload_refusal(state, content.is_some()) {
        return Err(problem.into());
    }
    let task_id = arguments.string("task_id")?;
    let call = arguments.write_call(caller, WriteOperation::RegisterAgentFile, target(&task_id));
    let written = write_once(state, call, async |write| {
        let store = start_agent_file_store(write, streams, caller, target(&task_id), input).await?;
        let id = record_id(&store.id)?;
        Ok::<_, ToolError>((store, recorded(id)))
    })
    .await?;
    // The key holds the start alone, so a repeat that finds the store open takes the steps after it again.
    let store = match written {
        Written::First(store) => store,
        Written::Repeated(outcome) => {
            let id = first_id(&outcome)?;
            match read_started_agent_file(state, caller, &id.to_string()).await? {
                StartedAgentFile::Completed(file) => return value(file),
                StartedAgentFile::Finding(_)
                | StartedAgentFile::Knowledge(_)
                | StartedAgentFile::Staged(_) => {
                    return Err(ToolError::internal());
                }
                StartedAgentFile::Open(store) => store,
            }
        }
    };
    let Some(content) = content else {
        return value(store);
    };
    let at = FileAt {
        space: &store.space_id,
        file: &store.file_id,
    };
    if store.received < store.declared_size {
        let part = StorePart {
            at: at.clone(),
            store: &store.id,
            offset: 0,
        };
        let bytes = stream::iter([Ok(content.into())]).boxed();
        put_agent_file_part(state, streams, caller, part, bytes).await?;
    }
    let report = StoreReport {
        at: Some(at),
        store: &store.id,
        sent: store.declared_size,
    };
    let mut response = value(report_agent_file(state, streams, caller, report).await?)?;
    if !store.removed.is_empty() {
        response["removed"] = value(store.removed)?;
    }
    Ok(response)
}

async fn complete(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    arguments: &Arguments,
    store: &str,
) -> Result<AgentFileCompleted, ToolError> {
    let call = arguments.write_call(
        caller,
        WriteOperation::CompleteAgentFile,
        CallTarget::Object(TargetKind::File, store),
    );
    // Preparing finishes the object outside any transaction, so a key that can't write is refused before it.
    let written = match find_repeat::<ToolError>(state, &call).await? {
        Some(id) => Written::Repeated(id),
        None => {
            // The server counted the bytes as they came, so it asks for no count of them.
            let report = StoreReport {
                at: None,
                store,
                sent: read_agent_file_store_size(state, caller, store).await?,
            };
            let prepared = prepare_agent_file_report(state, streams, caller, report).await?;
            let store_id = record_id(store)?;
            write_once(state, call, async |write| {
                let file = complete_agent_file(write, caller, prepared).await?;
                Ok::<_, ToolError>((file, recorded(store_id)))
            })
            .await?
        }
    };
    match written {
        Written::First(file) => Ok(file),
        Written::Repeated(outcome) => {
            let id = first_id(&outcome)?;
            match read_started_agent_file(state, caller, &id.to_string()).await? {
                StartedAgentFile::Completed(file) => Ok(file),
                StartedAgentFile::Finding(_)
                | StartedAgentFile::Knowledge(_)
                | StartedAgentFile::Open(_)
                | StartedAgentFile::Staged(_) => Err(ToolError::internal()),
            }
        }
    }
}
