use lorebay_core::{
    Caller, CheckpointContent, FileStreams, LibraryState, NewAgentFileStore, Page, StoreReport,
    TaskRead, TaskTarget, TaskTitle, add_checkpoint, change_task, claim_task, create_task,
    get_agent_file_download, list_spaces, list_tasks, plan_task, read_task, release_task,
    report_agent_file, start_agent_file_store,
};
use rmcp::model::CallToolResult;
use serde::Serialize;
use serde_json::{Value, json};

use super::arguments::Arguments;
use super::catalog::ToolName;
use super::error::ToolError;

mod knowledge;

pub(super) async fn call(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    name: ToolName,
    arguments: Arguments,
) -> Result<CallToolResult, ToolError> {
    let result = match name {
        ToolName::ListSpaces => page_response(list_spaces(state, caller, arguments.page()?).await?),
        ToolName::CreateTask => create(state, caller, &arguments).await,
        ToolName::ClaimTask | ToolName::ReleaseTask => hold(state, caller, name, &arguments).await,
        ToolName::UpdateTask => update(state, caller, &arguments).await,
        ToolName::ListTasks => {
            let (options, filters) = arguments.tasks()?;
            page_response(
                list_tasks(state, caller, &arguments.string("space")?, options, filters).await?,
            )
        }
        ToolName::GetTask => {
            let space = arguments.string("space")?;
            let task_id = arguments.string("task_id")?;
            task_response(
                read_task(
                    state,
                    caller,
                    &space,
                    id_only(&task_id),
                    arguments.include()?,
                )
                .await?,
            )
        }
        ToolName::AddCheckpoint => append(state, caller, &arguments).await,
        ToolName::CreateAgentFile => register(state, streams, caller, &arguments).await,
        ToolName::CompleteAgentFile => complete(state, streams, caller, &arguments).await,
        ToolName::GetAgentFileUrl => value(
            get_agent_file_download(
                state,
                caller,
                &arguments.string("space")?,
                &arguments.string("key")?,
            )
            .await?,
        ),
        ToolName::ListKnowledge => knowledge::list(state, caller, &arguments).await,
        ToolName::ReadKnowledge => knowledge::read(state, caller, &arguments).await,
        ToolName::CreatePersonRequest => {
            return knowledge::propose(state, caller, &arguments).await;
        }
        ToolName::ListPersonRequests => knowledge::person_requests(state, caller, &arguments).await,
        ToolName::RevisePersonRequest => return knowledge::revise(state, caller, &arguments).await,
        ToolName::GetPersonRequest => {
            return knowledge::person_request(state, caller, &arguments).await;
        }
    }?;
    Ok(CallToolResult::structured(result))
}

async fn register(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let task_id = arguments.string("task_id")?;
    let input = NewAgentFileStore {
        file: arguments.agent_file()?,
        size: arguments.unsigned("size")?,
    };
    let store = state
        .run_write(async |write| {
            start_agent_file_store(write, streams, caller, target(&task_id), input).await
        })
        .await?;
    value(store)
}

async fn complete(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let store = arguments.string("store_id")?;
    let sent = arguments.unsigned("sent")?;
    value(
        report_agent_file(
            state,
            streams,
            caller,
            StoreReport {
                at: None,
                store: &store,
                sent,
            },
        )
        .await?,
    )
}

async fn create(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let title = TaskTitle::try_from(arguments.string("title")?)
        .map_err(|error| ToolError::task_text("title", error))?;
    let space = arguments.string("space")?;
    let task = state
        .run_write(async |write| {
            if arguments.enabled("planned") {
                plan_task(write, caller, &space, title).await
            } else {
                create_task(write, caller, &space, title).await
            }
        })
        .await?;
    value(task)
}

async fn update(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let task_id = arguments.string("task_id")?;
    let changes = arguments.changes()?;
    let read = state
        .run_write(async |write| change_task(write, caller, target(&task_id), changes).await)
        .await?;
    let task_title = read.task.title.clone();
    let mut response = task_response(read)?;
    response["task_title"] = json!(task_title);
    Ok(response)
}

async fn append(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let task_id = arguments.string("task_id")?;
    let content = CheckpointContent::try_from(arguments.string("content")?)
        .map_err(|error| ToolError::task_text("content", error))?;
    let checkpoint = state
        .run_write(async |write| add_checkpoint(write, caller, target(&task_id), content).await)
        .await?;
    value(checkpoint)
}

fn target(task_id: &str) -> TaskTarget<'_> {
    TaskTarget {
        path_space: None,
        task_id,
    }
}

// Core reads a key inside the named space; tools take the ID alone, so a key finds no task.
fn id_only(task_id: &str) -> &str {
    let is_key = task_id
        .strip_prefix("T-")
        .and_then(|number| number.parse::<i64>().ok())
        .is_some_and(|number| number > 0 && task_id == format!("T-{number}"));
    if is_key { "" } else { task_id }
}

fn task_response(read: TaskRead) -> Result<Value, ToolError> {
    let mut result = value(read.task)?;
    result["files"] = value(read.files)?;
    if let Some(outline) = read.outline {
        result["outline"] = page_response(outline)?;
    }
    if let Some(results) = read.results {
        result["results"] = page_response(results)?;
    }
    Ok(result)
}

fn page_response<T: Serialize>(page: Page<T>) -> Result<Value, ToolError> {
    let meta = match page.next_cursor {
        Some(next_cursor) => json!({"next_cursor": next_cursor}),
        None => json!({}),
    };
    Ok(json!({"data": value(page.items)?, "meta": meta}))
}

fn value(data: impl Serialize) -> Result<Value, ToolError> {
    serde_json::to_value(data).map_err(|error| {
        tracing::error!(%error, "MCP result serialization failed");
        ToolError::internal()
    })
}

async fn hold(
    state: &LibraryState,
    caller: &Caller,
    name: ToolName,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let task_id = arguments.string("task_id")?;
    let read = state
        .run_write(async |write| {
            if name == ToolName::ClaimTask {
                claim_task(write, caller, target(&task_id)).await
            } else {
                release_task(write, caller, target(&task_id)).await
            }
        })
        .await?;
    task_response(read)
}
