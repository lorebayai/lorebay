use sea_orm::{ActiveModelTrait, DatabaseTransaction, IntoActiveModel, Set};

use crate::domain::stored::{require_stored_id, stored_id, stored_time};
use crate::entity::{
    space_knowledge as entry, space_knowledge_proposal as proposal,
    space_person_request as person_request,
};
use crate::operation::object_refs;
use crate::repository::{
    KnowledgeProposalRepository, KnowledgeRepository, PersonRequestRepository, TaskRepository,
};
use crate::{CallTarget, Caller, Refs, Write, WriteOperation};

use super::key::ItemRef;
use super::knowledge::{append_version, apply_changes, ensure_name_available, next_version};
use super::person_requests::person_request_result;
use super::request_routing::lock_request_space;
use super::space_access::{READ_ROLES, SpaceRole};
use super::spaces::SpaceIdentity;
use super::time::now_millis;
use super::{
    KnowledgeChanges, PersonRequest, PersonRequestError, PersonRequestRejection, SpaceAccessError,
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
    let (parent, model, _, role) = decision_person_request(write, caller, space, key).await?;
    if role == SpaceRole::Contributor && Some(model.requested_by) == stored_id(&caller.person_id) {
        return Err(PersonRequestError::OwnParty);
    }
    check_revision(&model, revision)?;
    let entry = apply_person_request(write.transaction(), caller, &model).await?;
    let mut refs = vec![object_refs("request", parent.id, Some(parent.space_id))];
    if model.action != "delete" || model.base_version != entry.latest_version {
        let mut knowledge_ref = object_refs("knowledge", entry.id, Some(entry.space_id));
        knowledge_ref.version = entry.latest_version;
        refs.push(knowledge_ref);
    }
    let proposal_id = model.id;
    save_decision(write.transaction(), caller, model, "approved", None).await?;
    refs.extend(close_if_decided(write.transaction(), caller, parent.clone()).await?);
    let result = person_request_result(
        caller,
        write.handle(),
        &parent.space_id.to_string(),
        ItemRef::Id(&parent.id.to_string()),
    )
    .await?;
    write.record_metadata(
        WriteOperation::ApprovePersonRequest,
        &caller.tenant_id,
        refs,
        [
            (
                "request_resolved".to_owned(),
                serde_json::json!(result.details.status == super::PersonRequestStatus::Resolved),
            ),
            ("proposal_id".to_owned(), serde_json::json!(proposal_id)),
            ("decision".to_owned(), serde_json::json!("approved")),
        ]
        .into(),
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
    let (parent, model, _, _) = decision_person_request(write, caller, space, key).await?;
    check_revision(&model, rejection.revision)?;
    if model.action == "create" {
        let repository = KnowledgeRepository::builder()
            .connection(write.transaction())
            .build();
        let entry = repository
            .lock_by_id(&model.knowledge_id.to_string())
            .await?
            .ok_or(PersonRequestError::NotFound)?;
        if entry.latest_version.is_none() {
            let mut entry = entry.into_active_model();
            entry.name_key = Set(None);
            entry.deleted_at = Set(Some(stored_time(now_millis()?)?));
            entry.updated_at = Set(stored_time(now_millis()?)?);
            repository.update(entry).await?;
        }
    }
    let proposal_id = model.id;
    save_decision(
        write.transaction(),
        caller,
        model,
        "rejected",
        Some(rejection.reason),
    )
    .await?;
    let mut refs = vec![object_refs("request", parent.id, Some(parent.space_id))];
    refs.extend(close_if_decided(write.transaction(), caller, parent.clone()).await?);
    let result = person_request_result(
        caller,
        write.handle(),
        &parent.space_id.to_string(),
        ItemRef::Id(&parent.id.to_string()),
    )
    .await?;
    write.record_metadata(
        WriteOperation::RejectPersonRequest,
        &caller.tenant_id,
        refs,
        [
            (
                "request_resolved".to_owned(),
                serde_json::json!(result.details.status == super::PersonRequestStatus::Resolved),
            ),
            ("proposal_id".to_owned(), serde_json::json!(proposal_id)),
            ("decision".to_owned(), serde_json::json!("rejected")),
        ]
        .into(),
    );
    Ok(result)
}

async fn decision_person_request(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    selector: &str,
) -> Result<
    (
        person_request::Model,
        proposal::Model,
        SpaceIdentity,
        SpaceRole,
    ),
    PersonRequestError,
> {
    let space = super::space_access::check_space(write.access(), caller, space, READ_ROLES).await?;
    caller.person()?;
    let candidates = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .candidates(&space.space.id.to_string(), selector)
        .await?;
    if candidates.len() > 1 {
        return Err(PersonRequestError::AmbiguousProposal);
    }
    let observed = candidates.first().ok_or(PersonRequestError::NotFound)?;
    lock_parent_child(
        write,
        caller,
        &space.space.id.to_string(),
        ItemRef::Id(&observed.request_id.to_string()),
        &observed.id.to_string(),
    )
    .await
}

pub(super) async fn lock_parent_child(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    item: ItemRef<'_>,
    child: &str,
) -> Result<
    (
        person_request::Model,
        proposal::Model,
        SpaceIdentity,
        SpaceRole,
    ),
    PersonRequestError,
> {
    let space = lock_request_space(write, caller, space, READ_ROLES).await?;
    if space.role == SpaceRole::Viewer {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    let requests = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let observed = requests
        .read(&space.space.id.to_string(), item)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    if let Some(task) = observed.from_task_id {
        TaskRepository::builder()
            .connection(write.transaction())
            .build()
            .lock_by_id(&task.to_string())
            .await?;
    }
    let parent = requests
        .locked(&space.space.id.to_string(), item)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let child = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .locked(parent.id, child)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    if parent.status != "pending" || child.status != "pending" {
        return Err(PersonRequestError::Decided);
    }
    let role = space.role;
    Ok((parent, child, space.into(), role))
}

async fn save_decision(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    model: proposal::Model,
    status: &str,
    reason: Option<String>,
) -> Result<(), PersonRequestError> {
    let mut model = model.into_active_model();
    model.status = Set(status.to_owned());
    model.decided_by = Set(Some(require_stored_id(&caller.person_id)?));
    model.decided_at = Set(Some(stored_time(now_millis()?)?));
    model.reject_reason = Set(reason);
    KnowledgeProposalRepository::builder()
        .connection(transaction)
        .build()
        .update(model)
        .await?;
    Ok(())
}

async fn close_if_decided(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    parent: person_request::Model,
) -> Result<Option<Refs>, PersonRequestError> {
    let children = KnowledgeProposalRepository::builder()
        .connection(transaction)
        .build()
        .children(&[parent.id])
        .await?;
    if children.iter().any(|(child, _)| child.status == "pending") {
        return Ok(None);
    }
    let mut model = parent.clone().into_active_model();
    model.status = Set("resolved".to_owned());
    model.open_task_id = Set(None);
    model.decided_by = Set(Some(require_stored_id(&caller.person_id)?));
    model.decided_at = Set(Some(stored_time(now_millis()?)?));
    PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .update(model)
        .await?;
    resume_waiting_task(transaction, caller, &parent).await
}

async fn apply_person_request(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    person_request: &proposal::Model,
) -> Result<entry::Model, PersonRequestError> {
    if person_request.action == "create" {
        return apply_create(transaction, caller, person_request).await;
    }
    let id = person_request.knowledge_id;
    let entry = KnowledgeRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_id(&id.to_string())
        .await?
        .ok_or(PersonRequestError::Outdated)?;
    if entry.latest_version != person_request.base_version
        || Some(&entry.name) != person_request.base_name.as_ref()
    {
        return Err(PersonRequestError::Outdated);
    }
    if person_request.action == "delete" {
        return apply_delete(
            transaction,
            caller,
            entry,
            &person_request.request_id.to_string(),
        )
        .await;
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
        Some(&person_request.request_id.to_string()),
    )
    .await?)
}

async fn apply_create(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    proposal: &proposal::Model,
) -> Result<entry::Model, PersonRequestError> {
    let repository = KnowledgeRepository::builder()
        .connection(transaction)
        .build();
    let entry = repository
        .lock_by_id(&proposal.knowledge_id.to_string())
        .await?
        .filter(|entry| entry.latest_version.is_none() && entry.name_key.is_some())
        .ok_or(PersonRequestError::Outdated)?;
    let mut entry = entry.into_active_model();
    entry.latest_version = Set(Some(1));
    entry.updated_at = Set(stored_time(now_millis()?)?);
    let entry = repository.update(entry).await?;
    let summary = proposal
        .new_summary
        .clone()
        .ok_or_else(|| anyhow::anyhow!("Create proposal has no summary"))?;
    let content = proposal
        .new_content
        .clone()
        .ok_or_else(|| anyhow::anyhow!("Create proposal has no content"))?;
    append_version(
        transaction,
        caller,
        &entry,
        Some((summary, content)),
        Some(&proposal.request_id.to_string()),
    )
    .await?;
    Ok(entry)
}

fn check_revision(model: &proposal::Model, revision: i64) -> Result<(), PersonRequestError> {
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
    model.latest_version = Set(Some(version));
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
