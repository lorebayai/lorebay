use lorebay_core::{
    CallTarget, Caller, CheckpointContent, CreatedTask, FileStreams, LibraryState, Page, TaskError,
    TaskRead, TaskTarget, TaskTitle, Write, WriteOperation, add_checkpoint, change_task,
    claim_task, create_task, decode_task_id, encode_task_id, get_agent_file_download, list_spaces,
    list_tasks, plan_task, read_checkpoint, read_task_by_id, release_task,
};
use rmcp::model::CallToolResult;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::arguments::Arguments;
use super::catalog::ToolName;
use super::error::ToolError;
use super::idempotency::{Written, record_id, write_once};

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
        ToolName::ListSpaces => page_response(
            list_spaces(
                state,
                caller,
                arguments.page()?,
                arguments.spaces_q()?.as_ref(),
            )
            .await?,
        ),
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
    let planned = arguments.enabled("planned");
    let operation = if planned {
        WriteOperation::CreateTask
    } else {
        WriteOperation::StartTask
    };
    let call = arguments.write_call(caller, operation, CallTarget::Space(&space));
    let written = write_once(state, call, async |write| {
        let task = if planned {
            plan_task(write, caller, &space, title).await?
        } else {
            create_task(write, caller, &space, title).await?
        };
        let id = task_record(task.task_id.expose())?;
        Ok((task, id))
    })
    .await?;
    let task = match written {
        Written::First(task) => task,
        Written::Repeated(id) => {
            let read = read_task_by_id(state, caller, &encode_task_id(id), None).await?;
            CreatedTask {
                task_title: read.task.title,
                key: read.task.key,
                task_id: read.task.task_id,
            }
        }
    };
    value(task)
}

async fn update(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let changes = arguments.changes()?;
    let read = write_task(
        state,
        caller,
        arguments,
        WriteOperation::ChangeTask,
        async |write: &mut Write<'_>, target: TaskTarget<'_>| {
            change_task(write, caller, target, changes).await
        },
    )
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
    let call = arguments.write_call(caller, WriteOperation::AddCheckpoint, target(&task_id));
    let written = write_once(state, call, async |write| {
        let checkpoint = add_checkpoint(write, caller, target(&task_id), content).await?;
        let id = record_id(&checkpoint.id)?;
        Ok((checkpoint, id))
    })
    .await?;
    let checkpoint = match written {
        Written::First(checkpoint) => checkpoint,
        Written::Repeated(id) => read_checkpoint(state, caller, &task_id, &id.to_string()).await?,
    };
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
    let read = if name == ToolName::ClaimTask {
        write_task(
            state,
            caller,
            arguments,
            WriteOperation::ClaimTask,
            async |write: &mut Write<'_>, target: TaskTarget<'_>| {
                claim_task(write, caller, target).await
            },
        )
        .await?
    } else {
        write_task(
            state,
            caller,
            arguments,
            WriteOperation::ReleaseTask,
            async |write: &mut Write<'_>, target: TaskTarget<'_>| {
                release_task(write, caller, target).await
            },
        )
        .await?
    };
    task_response(read)
}

async fn write_task(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
    operation: WriteOperation,
    write: impl AsyncFnOnce(&mut Write<'_>, TaskTarget<'_>) -> Result<TaskRead, TaskError>,
) -> Result<TaskRead, ToolError> {
    let task_id = arguments.string("task_id")?;
    let call = arguments.write_call(caller, operation, target(&task_id));
    match write_once(state, call, async |context| {
        let read = write(context, target(&task_id)).await?;
        let id = task_record(read.task.task_id.expose())?;
        Ok((read, id))
    })
    .await?
    {
        Written::First(read) => Ok(read),
        Written::Repeated(_) => Ok(read_task_by_id(state, caller, &task_id, None).await?),
    }
}

fn task_record(task_id: &str) -> Result<Uuid, ToolError> {
    decode_task_id(task_id).ok_or_else(ToolError::internal)
}
