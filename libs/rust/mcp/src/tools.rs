use lorebay_core::{
    Caller, CheckpointContent, FileStreams, LibraryState, Page, TaskRead, TaskTarget, TaskTitle,
    add_checkpoint, change_task, claim_task, create_task, get_agent_file_download, list_spaces,
    list_tasks, plan_task, read_task_by_id, release_task,
};
use rmcp::model::CallToolResult;
use serde::Serialize;
use serde_json::{Value, json};

use super::arguments::Arguments;
use super::catalog::ToolName;
use super::error::ToolError;

mod files;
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
                list_tasks(state, caller, &arguments.id("space_id")?, options, filters).await?,
            )
        }
        ToolName::GetTask => task_response(
            read_task_by_id(
                state,
                caller,
                &arguments.string("task_id")?,
                arguments.include()?,
            )
            .await?,
        ),
        ToolName::AddCheckpoint => append(state, caller, &arguments).await,
        ToolName::UploadAgentFile => files::upload(state, streams, caller, &arguments).await,
        ToolName::GetAgentFileUrl => {
            value(get_agent_file_download(state, caller, &arguments.string("file_id")?).await?)
        }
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

async fn create(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let title = TaskTitle::try_from(arguments.string("title")?)
        .map_err(|error| ToolError::task_text("title", error))?;
    let space = arguments.id("space_id")?;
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
