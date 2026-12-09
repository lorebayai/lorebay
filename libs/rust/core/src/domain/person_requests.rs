use super::people::people_names;
use std::slice::from_ref;

use sea_orm::{ActiveModelTrait, DatabaseTransaction, IntoActiveModel};
use serde::Serialize;
use typed_builder::TypedBuilder;

use crate::domain::stored::{require_stored_id, stored_time, wire_time};
use crate::entity::{space, space_person_request as person_request};
use crate::operation::OperationAccess;
use crate::operation::object_refs;
use crate::repository::{
    KnowledgeRepository, PersonRequestRepository, SpaceRepository, SpaceSlugRepository,
};
use crate::{
    CallTarget, Caller, LibraryState, OperationHandle, Refs, TargetKind, Write, WriteOperation,
};

use super::id::primary_key;
use super::key::{ItemRef, KeyKind, format_key};
use super::person_request_list::{PersonRequestListItem, named_items};
use super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceAccessError, WRITE_ROLES, check_space,
};
use super::task_access::{TaskAction, check_task};
use super::time::now_millis;
use super::{KnowledgeError, PersonRequestContent, PersonRequestError, PersonRequestSource};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonRequest {
    #[serde(flatten)]
    pub details: PersonRequestListItem,
    pub new_content: Option<String>,
    pub from_task_key: Option<String>,
    pub base_version: Option<i64>,
    pub decided_by: Option<String>,
    pub decided_at: Option<i64>,
    pub reject_reason: Option<String>,
    pub base_name: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SubmittedPersonRequest {
    #[serde(flatten)]
    pub person_request: PersonRequest,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_title: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonRequestSpace {
    pub id: String,
    pub slug: String,
    pub name: String,
}

impl From<AuthorizedSpace> for PersonRequestSpace {
    fn from(authorized: AuthorizedSpace) -> Self {
        Self {
            id: authorized.space.id.to_string(),
            slug: authorized.slug,
            name: authorized.space.name,
        }
    }
}

pub async fn submit_person_request(
    write: &mut Write<'_>,
    caller: &Caller,
    source: PersonRequestSource<'_>,
    content: PersonRequestContent,
) -> Result<SubmittedPersonRequest, PersonRequestError> {
    let (request, _) = submit_request(write, caller, source, content).await?;
    Ok(request)
}

pub async fn submit_person_request_with_space(
    write: &mut Write<'_>,
    caller: &Caller,
    source: PersonRequestSource<'_>,
    content: PersonRequestContent,
) -> Result<(SubmittedPersonRequest, PersonRequestSpace), PersonRequestError> {
    let (request, space_id) = submit_request(write, caller, source, content).await?;
    let space = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&space_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Request space is missing"))?;
    let slug = SpaceSlugRepository::builder()
        .connection(write.transaction())
        .build()
        .current(&space_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Request space has no slug"))?;
    Ok((
        request,
        PersonRequestSpace {
            id: space.id.to_string(),
            slug: slug.slug,
            name: space.name,
        },
    ))
}

pub async fn read_person_request(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    key: &str,
) -> Result<PersonRequest, PersonRequestError> {
    let (request, _) = read_person_request_with_space(state, caller, space, key).await?;
    Ok(request)
}

pub async fn read_person_request_with_space(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    key: &str,
) -> Result<(PersonRequest, PersonRequestSpace), PersonRequestError> {
    state
        .run_read(
            caller,
            "get_request",
            CallTarget::Space(space),
            async |handle| {
                let item = ItemRef::parse(KeyKind::Request, key);
                request_in_space(state, handle, caller, space, item).await
            },
        )
        .await
}

/// Reads a request by its ID alone, with its space, as `read_person_request_with_space` would; one in no space the caller can read is `NotFound`.
pub async fn read_person_request_by_id(
    state: &LibraryState,
    caller: &Caller,
    request_id: &str,
) -> Result<(PersonRequest, PersonRequestSpace), PersonRequestError> {
    state
        .run_read(
            caller,
            "get_request",
            CallTarget::Object(TargetKind::Request, request_id),
            async |handle| {
                handle
                    .check_live_tenant(&caller.tenant_id)
                    .await
                    .map_err(SpaceAccessError::from)?;
                let space = PersonRequestRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .space_of(&caller.tenant_id, request_id)
                    .await?
                    .ok_or(PersonRequestError::NotFound)?;
                request_in_space(
                    state,
                    handle,
                    caller,
                    &space.to_string(),
                    ItemRef::Id(request_id),
                )
                .await
                .map_err(unknown_request)
            },
        )
        .await
}

async fn submit_request(
    write: &mut Write<'_>,
    caller: &Caller,
    source: PersonRequestSource<'_>,
    content: PersonRequestContent,
) -> Result<(SubmittedPersonRequest, String), PersonRequestError> {
    write
        .begin_operation(
            caller,
            WriteOperation::SubmitPersonRequest,
            call_target(source),
        )
        .await??;
    let wait = matches!(source, PersonRequestSource::WaitingTask(_));
    let (space_id, task) = submission_space(write, caller, source).await?;
    let mut model = proposed_model(write.transaction(), caller, &space_id, content).await?;
    model.from_task_id = task
        .as_ref()
        .map(|(id, _)| require_stored_id(id))
        .transpose()?;
    model.number = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .take_number(&space_id, space::Column::NextPersonRequestNumber)
        .await?;
    let number = model.number;
    let task_refs = if wait && let Some((id, _)) = &task {
        Some(wait_for_request(write, caller, id, &model.id.to_string(), number).await?)
    } else {
        None
    };
    let mut refs = vec![object_refs("request", model.id, Some(model.space_id))];
    refs.extend(task_refs);
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(model.into_active_model())
        .await?;
    let result = person_request_result(
        &caller.tenant_id,
        write.handle(),
        &space_id,
        ItemRef::Key(number),
    )
    .await?;
    write.record(WriteOperation::SubmitPersonRequest, &caller.tenant_id, refs);
    Ok((
        SubmittedPersonRequest {
            person_request: result,
            task_title: task.map(|(_, title)| title),
        },
        space_id,
    ))
}

pub(super) async fn person_request_result(
    tenant: &str,
    handle: OperationHandle<'_>,
    space: &str,
    item: ItemRef<'_>,
) -> Result<PersonRequest, PersonRequestError> {
    let row = PersonRequestRepository::builder()
        .connection(handle.transaction())
        .build()
        .read(space, item)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let names = people_names(
        handle.transaction(),
        tenant,
        &[
            Some(row.model.requested_by.to_string()),
            row.model.decided_by.map(|id| id.to_string()),
            row.model.revised_by.map(|id| id.to_string()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>(),
    )
    .await?;
    let details = named_items(from_ref(&row), &names, handle.transaction())
        .await?
        .pop()
        .ok_or_else(|| anyhow::anyhow!("Request is missing"))?;
    let decided_by = row
        .model
        .decided_by
        .as_ref()
        .map(|id| {
            names
                .get(&id.to_string())
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("Person name is missing"))
        })
        .transpose()?;
    Ok(PersonRequest {
        details,
        new_content: row.model.new_content,
        from_task_key: row
            .task_number
            .map(|number| format_key(KeyKind::Task, number)),
        base_version: row.model.base_version,
        decided_by,
        decided_at: row.model.decided_at.map(wire_time),
        reject_reason: row.model.reject_reason,
        base_name: row.model.base_name,
    })
}

async fn submission_space(
    write: &Write<'_>,
    caller: &Caller,
    source: PersonRequestSource<'_>,
) -> Result<(String, Option<(String, String)>), PersonRequestError> {
    match source {
        PersonRequestSource::Space(key) => {
            let space = check_space(write.access(), caller, key, WRITE_ROLES).await?;
            caller.person()?;
            Ok((space.space.id.to_string(), None))
        }
        PersonRequestSource::Task(target) | PersonRequestSource::WaitingTask(target) => {
            caller.agent()?;
            let task = check_task(
                write.access(),
                caller,
                target.check(TaskAction::SubmitPersonRequest),
            )
            .await?;
            Ok((
                task.space_id.to_string(),
                Some((task.id.to_string(), task.title)),
            ))
        }
    }
}

async fn proposed_model(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    space: &str,
    content: PersonRequestContent,
) -> Result<person_request::Model, PersonRequestError> {
    let (action, target, name, summary, content) = match content {
        PersonRequestContent::Create(input) => (
            "create",
            None,
            Some(input.name),
            Some(input.summary),
            Some(input.content),
        ),
        PersonRequestContent::Change(target, changes) => (
            "change",
            Some(target),
            changes.name,
            changes.summary,
            changes.content,
        ),
        PersonRequestContent::Delete(target) => ("delete", Some(target), None, None, None),
    };
    let entry = match target {
        Some(target) => Some(
            KnowledgeRepository::builder()
                .connection(transaction)
                .build()
                .target(space, &target, false)
                .await?
                .ok_or(KnowledgeError::NotFound)?,
        ),
        None => None,
    };
    Ok(person_request::Model {
        id: primary_key(),
        space_id: require_stored_id(space)?,
        number: 0,
        action: action.to_owned(),
        knowledge_id: entry.as_ref().map(|entry| entry.id),
        base_version: entry.as_ref().map(|entry| entry.latest_version),
        base_name: entry.map(|entry| entry.name),
        revision: 1,
        reviser_agent_name: None,
        revised_by: None,
        revised_at: None,
        new_name: name,
        new_summary: summary,
        new_content: content,
        requested_by: require_stored_id(&caller.person_id)?,
        requester_agent_name: caller.agent_name.clone(),
        from_task_id: None,
        status: "pending".to_owned(),
        decided_by: None,
        decided_at: None,
        reject_reason: None,
        created_at: stored_time(now_millis()?)?,
    })
}

async fn wait_for_request(
    write: &Write<'_>,
    caller: &Caller,
    task_id: &str,
    request_id: &str,
    number: i64,
) -> Result<Refs, PersonRequestError> {
    let repository = crate::repository::TaskRepository::builder()
        .connection(write.transaction())
        .build();
    let mut task = repository
        .lock_by_id(task_id)
        .await?
        .ok_or(super::TaskAccessError::NotFound)?;
    if task.state != "working" {
        return Err(super::TaskAccessError::StateInvalid(task.state).into());
    }
    task.state = "waiting".to_owned();
    super::task_state::record_state_change(&mut task, caller, now_millis()?)?;
    task.state_reason = Some(format!(
        "Waiting on request {}",
        format_key(KeyKind::Request, number)
    ));
    task.waiting_request_id = Some(require_stored_id(request_id)?);
    let mut refs = object_refs("task", task.id, Some(task.space_id));
    refs.version = (task.result_version > 0).then_some(task.result_version);
    repository
        .update(task.into_active_model().reset_all())
        .await?;
    Ok(refs)
}

fn call_target(source: PersonRequestSource<'_>) -> CallTarget<'_> {
    match source {
        PersonRequestSource::Space(space) => CallTarget::Space(space),
        PersonRequestSource::Task(target) | PersonRequestSource::WaitingTask(target) => {
            target.into()
        }
    }
}

async fn request_in_space(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    item: ItemRef<'_>,
) -> Result<(PersonRequest, PersonRequestSpace), PersonRequestError> {
    let access = OperationAccess::Read(state, handle);
    let space = check_space(access, caller, space, READ_ROLES).await?;
    let request =
        person_request_result(&caller.tenant_id, handle, &space.space.id.to_string(), item).await?;
    Ok((request, space.into()))
}

// A call by request ID names no space, so a space the caller can't see answers as an unknown request.
pub(super) fn unknown_request(error: PersonRequestError) -> PersonRequestError {
    match error {
        PersonRequestError::Access(SpaceAccessError::NotFound) => PersonRequestError::NotFound,
        error => error,
    }
}
