use sea_orm::{ActiveModelTrait, DatabaseTransaction, IntoActiveModel, Set};

use crate::domain::stored::{require_stored_id, stored_id, stored_time};
use crate::entity::{space_knowledge as entry, space_person_request as person_request};
use crate::operation::object_refs;
use crate::repository::{KnowledgeRepository, PersonRequestRepository, TaskRepository};
use crate::{CallTarget, Caller, Refs, Write, WriteOperation};

use super::key::{ItemRef, KeyKind};
use super::knowledge::{
    append_version, apply_changes, ensure_name_available, insert_entry, next_version,
};
use super::person_requests::person_request_result;
use super::space_access::{READ_ROLES, SpaceRole, check_space};
use super::time::now_millis;
use super::{
    KnowledgeChanges, KnowledgeError, PersonRequest, PersonRequestError, PersonRequestRejection,
    SpaceAccessError,
};

pub async fn approve_person_request(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    key: &str,
    revision: i64,
) -> Result<PersonRequest, PersonRequestError> {
    write
        .begin_operation(
            caller,
            WriteOperation::ApprovePersonRequest,
            CallTarget::Space(space),
        )
        .await??;
    let (model, role) = decision_person_request(write, caller, space, key).await?;
    if role == SpaceRole::Contributor && Some(model.requested_by) == stored_id(&caller.person_id) {
        return Err(PersonRequestError::OwnParty);
    }
    check_revision(&model, revision)?;
    let entry = apply_person_request(write.transaction(), caller, &model).await?;
    let resumed = resume_waiting_task(write.transaction(), caller, &model).await?;
    let mut refs = vec![object_refs("request", model.id, Some(model.space_id))];
    refs.extend(resumed);
    if model.action != "delete" || model.base_version != Some(entry.latest_version) {
        let mut knowledge_ref = object_refs("knowledge", entry.id, Some(entry.space_id));
        knowledge_ref.version = Some(entry.latest_version);
        refs.push(knowledge_ref);
    }
    let number = model.number;
    let space_id = model.space_id;
    let mut model = model.into_active_model();
    model.knowledge_id = Set(Some(entry.id));
    model.status = Set("approved".to_owned());
    model.decided_by = Set(Some(require_stored_id(&caller.person_id)?));
    model.decided_at = Set(Some(stored_time(now_millis()?)?));
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    let result = person_request_result(
        &caller.tenant_id,
        write.handle(),
        &space_id.to_string(),
        ItemRef::Key(number),
    )
    .await?;
    write.record(
        WriteOperation::ApprovePersonRequest,
        &caller.tenant_id,
        refs,
    );
    Ok(result)
}

pub async fn reject_person_request(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    key: &str,
    rejection: PersonRequestRejection,
) -> Result<PersonRequest, PersonRequestError> {
    write
        .begin_operation(
            caller,
            WriteOperation::RejectPersonRequest,
            CallTarget::Space(space),
        )
        .await??;
    let (model, _) = decision_person_request(write, caller, space, key).await?;
    check_revision(&model, rejection.revision)?;
    let resumed = resume_waiting_task(write.transaction(), caller, &model).await?;
    let mut refs = vec![object_refs("request", model.id, Some(model.space_id))];
    refs.extend(resumed);
    let number = model.number;
    let space_id = model.space_id;
    let mut model = model.into_active_model();
    model.status = Set("rejected".to_owned());
    model.decided_by = Set(Some(require_stored_id(&caller.person_id)?));
    model.decided_at = Set(Some(stored_time(now_millis()?)?));
    model.reject_reason = Set(Some(rejection.reason));
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    let result = person_request_result(
        &caller.tenant_id,
        write.handle(),
        &space_id.to_string(),
        ItemRef::Key(number),
    )
    .await?;
    write.record(WriteOperation::RejectPersonRequest, &caller.tenant_id, refs);
    Ok(result)
}

async fn decision_person_request(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    key: &str,
) -> Result<(person_request::Model, SpaceRole), PersonRequestError> {
    let space = check_space(write.access(), caller, space, READ_ROLES).await?;
    caller.person()?;
    if space.role == SpaceRole::Viewer {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    let item = ItemRef::parse(KeyKind::Request, key);
    let requests = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let observed = requests
        .read(&space.space.id.to_string(), item)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    if let Some(task_id) = &observed.model.from_task_id {
        TaskRepository::builder()
            .connection(write.transaction())
            .build()
            .lock_by_id(&task_id.to_string())
            .await?;
    }
    let model = requests
        .locked(&space.space.id.to_string(), item)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    if model.status != "pending" {
        return Err(PersonRequestError::Decided);
    }
    Ok((model, space.role))
}

async fn apply_person_request(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    person_request: &person_request::Model,
) -> Result<entry::Model, PersonRequestError> {
    if person_request.action == "create" {
        return apply_create(transaction, caller, person_request).await;
    }
    let id = person_request
        .knowledge_id
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("Request has no target"))?;
    let entry = KnowledgeRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_id(&id.to_string())
        .await?
        .ok_or(PersonRequestError::Outdated)?;
    if Some(entry.latest_version) != person_request.base_version
        || Some(&entry.name) != person_request.base_name.as_ref()
    {
        return Err(PersonRequestError::Outdated);
    }
    if person_request.action == "delete" {
        return apply_delete(transaction, caller, entry, &person_request.id.to_string()).await;
    }
    if person_request.action != "change" {
        return Err(anyhow::anyhow!("Invalid request action").into());
    }
    if let Some(name) = &person_request.new_name {
        ensure_name_available(
            transaction,
            &person_request.space_id.to_string(),
            name,
            Some(&entry.id.to_string()),
        )
        .await?;
    }
    let changes = KnowledgeChanges::new(
        person_request.new_name.clone(),
        person_request.new_summary.clone(),
        person_request.new_content.clone(),
    )?;
    Ok(apply_changes(
        transaction,
        caller,
        entry,
        changes,
        Some(&person_request.id.to_string()),
    )
    .await?)
}

async fn apply_create(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    person_request: &person_request::Model,
) -> Result<entry::Model, PersonRequestError> {
    let name = person_request
        .new_name
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("Create request has no name"))?;
    let entry = insert_entry(transaction, &person_request.space_id.to_string(), name)
        .await
        .map_err(|error| match error {
            KnowledgeError::NameTaken { .. } => PersonRequestError::Outdated,
            other => other.into(),
        })?;
    let summary = person_request
        .new_summary
        .clone()
        .ok_or_else(|| anyhow::anyhow!("Create request has no summary"))?;
    let content = person_request
        .new_content
        .clone()
        .ok_or_else(|| anyhow::anyhow!("Create request has no content"))?;
    append_version(
        transaction,
        caller,
        &entry,
        Some((summary, content)),
        Some(&person_request.id.to_string()),
    )
    .await?;
    Ok(entry)
}

fn check_revision(model: &person_request::Model, revision: i64) -> Result<(), PersonRequestError> {
    if revision < 1 {
        return Err(PersonRequestError::InvalidRevision);
    }
    if model.revision != revision {
        return Err(PersonRequestError::RevisionChanged);
    }
    Ok(())
}

async fn apply_delete(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    entry: entry::Model,
    person_request: &str,
) -> Result<entry::Model, PersonRequestError> {
    if entry.deleted_at.is_some() {
        return Ok(entry);
    }
    let now = now_millis()?;
    let version = next_version(entry.latest_version)?;
    let mut model = entry.into_active_model();
    model.latest_version = Set(version);
    model.deleted_at = Set(Some(stored_time(now)?));
    model.updated_at = Set(stored_time(now)?);
    let entry = KnowledgeRepository::builder()
        .connection(transaction)
        .build()
        .update(model)
        .await?;
    append_version(transaction, caller, &entry, None, Some(person_request)).await?;
    Ok(entry)
}

async fn resume_waiting_task(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    request: &person_request::Model,
) -> Result<Option<Refs>, PersonRequestError> {
    let Some(id) = &request.from_task_id else {
        return Ok(None);
    };
    let repository = TaskRepository::builder().connection(transaction).build();
    let Some(mut task) = repository.lock_by_id(&id.to_string()).await? else {
        return Ok(None);
    };
    if task.state == "waiting" && task.waiting_request_id == Some(request.id) {
        task.state = "working".to_owned();
        super::task_state::record_state_change(&mut task, caller, now_millis()?)?;
        task.state_reason = None;
        task.waiting_request_id = None;
        let mut refs = object_refs("task", task.id, Some(task.space_id));
        refs.version = (task.result_version > 0).then_some(task.result_version);
        repository
            .update(task.into_active_model().reset_all())
            .await?;
        return Ok(Some(refs));
    }
    Ok(None)
}
