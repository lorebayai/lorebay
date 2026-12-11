use lorebay_core::{
    Caller, KnowledgeChanges, LibraryState, PersonRequestSource, PersonRequestSpace,
    list_knowledge, list_person_requests, read_knowledge_entry, read_knowledge_entry_by_id,
    read_person_request_by_id, revise_person_request_by_id, submit_person_request_with_space,
};
use rmcp::model::CallToolResult;
use serde::Serialize;
use serde_json::{Value, json};

use super::{Arguments, ToolError, page_response, target, value};

pub(super) async fn list(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    page_response(
        list_knowledge(
            state,
            caller,
            &arguments.id("space_id")?,
            arguments.page()?,
            arguments.knowledge_filters()?,
        )
        .await?,
    )
}

pub(super) async fn read(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let entry = match arguments.entry_id()? {
        Some(entry_id) => read_knowledge_entry_by_id(state, caller, &entry_id).await?,
        None => {
            let space = arguments.id("space_id")?;
            read_knowledge_entry(state, caller, &space, arguments.knowledge_target()?).await?
        }
    };
    value(entry)
}

pub(super) async fn propose(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<CallToolResult, ToolError> {
    let task_id = arguments.string("task_id")?;
    let content = arguments.person_request()?;
    let source = if arguments.enabled("wait") {
        PersonRequestSource::WaitingTask(target(&task_id))
    } else {
        PersonRequestSource::Task(target(&task_id))
    };
    let (request, space) = state
        .run_write(async |write| {
            submit_person_request_with_space(write, caller, source, content).await
        })
        .await?;
    request_result(request, space)
}

pub(super) async fn person_requests(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    page_response(
        list_person_requests(
            state,
            caller,
            &arguments.id("space_id")?,
            arguments.page()?,
            arguments.person_request_filters()?,
        )
        .await?,
    )
}

pub(super) async fn person_request(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<CallToolResult, ToolError> {
    let (request, space) =
        read_person_request_by_id(state, caller, &arguments.string("request_id")?).await?;
    request_result(request, space)
}

pub(super) async fn revise(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<CallToolResult, ToolError> {
    let request_id = arguments.string("request_id")?;
    let name = arguments.optional_string("name");
    let summary = arguments.optional_string("summary");
    let content = arguments.optional_string("content");
    let changes = if name.is_none() && summary.is_none() && content.is_none() {
        None
    } else {
        Some(KnowledgeChanges::new(name, summary, content)?)
    };
    let (request, space) = state
        .run_write(async |write| {
            revise_person_request_by_id(write, caller, &request_id, changes).await
        })
        .await?;
    request_result(request, space)
}

fn request_result(
    request: impl Serialize,
    space: PersonRequestSpace,
) -> Result<CallToolResult, ToolError> {
    let mut result = CallToolResult::structured(value(request)?);
    if let Some(content) = &mut result.structured_content {
        content["space"] = json!({"id": space.id, "slug": space.slug, "name": space.name});
    }
    Ok(result)
}
