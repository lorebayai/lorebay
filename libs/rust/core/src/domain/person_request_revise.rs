use sea_orm::{ActiveModelTrait, IntoActiveModel};
use serde::Serialize;
use typed_builder::TypedBuilder;

use crate::domain::stored::{require_stored_id, stored_id, stored_time};
use crate::entity::space_person_request;
use crate::operation::object_refs;
use crate::repository::{KnowledgeRepository, PersonRequestRepository};
use crate::{CallTarget, Caller, TargetKind, Write, WriteOperation};

use super::key::{ItemRef, KeyKind};
use super::person_requests::{person_request_result, unknown_request};
use super::space_access::{WRITE_ROLES, check_space};
use super::time::now_millis;
use super::{
    KnowledgeChanges, PersonRequest, PersonRequestError, PersonRequestSpace, SpaceAccessError,
};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RevisedPersonRequest {
    #[serde(flatten)]
    pub person_request: PersonRequest,
    pub was_outdated: bool,
}

pub async fn revise_person_request(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    key: &str,
    changes: Option<KnowledgeChanges>,
) -> Result<RevisedPersonRequest, PersonRequestError> {
    let (request, _) = revise_person_request_with_space(write, caller, space, key, changes).await?;
    Ok(request)
}

pub async fn revise_person_request_with_space(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    key: &str,
    changes: Option<KnowledgeChanges>,
) -> Result<(RevisedPersonRequest, PersonRequestSpace), PersonRequestError> {
    write
        .begin_operation(
            caller,
            WriteOperation::RevisePersonRequest,
            CallTarget::Space(space),
        )
        .await??;
    let item = ItemRef::parse(KeyKind::Request, key);
    revise_in_space(write, caller, space, item, changes).await
}

/// Revises a request by its ID alone, with the refusals of `revise_person_request_with_space`; one in no space the caller belongs to is `NotFound`.
pub async fn revise_person_request_by_id(
    write: &mut Write<'_>,
    caller: &Caller,
    request_id: &str,
    changes: Option<KnowledgeChanges>,
) -> Result<(RevisedPersonRequest, PersonRequestSpace), PersonRequestError> {
    write
        .begin_operation(
            caller,
            WriteOperation::RevisePersonRequest,
            CallTarget::Object(TargetKind::Request, request_id),
        )
        .await??;
    write
        .handle()
        .check_live_tenant(&caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let space = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .space_of(&caller.tenant_id, request_id)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    revise_in_space(
        write,
        caller,
        &space.to_string(),
        ItemRef::Id(request_id),
        changes,
    )
    .await
    .map_err(unknown_request)
}

async fn refresh_snapshot(
    write: &Write<'_>,
    model: &mut space_person_request::Model,
) -> Result<bool, PersonRequestError> {
    let knowledge = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build();
    if let Some(id) = &model.knowledge_id {
        let entry = knowledge
            .lock_by_id(&id.to_string())
            .await?
            .ok_or(super::KnowledgeError::NotFound)?;
        let outdated = model.base_version != Some(entry.latest_version)
            || model.base_name.as_ref() != Some(&entry.name);
        model.base_version = Some(entry.latest_version);
        model.base_name = Some(entry.name);
        return Ok(outdated);
    }
    let Some(name) = &model.new_name else {
        return Ok(false);
    };
    Ok(knowledge
        .by_name(&model.space_id.to_string(), &name.to_lowercase())
        .await?
        .is_some())
}

async fn revise_in_space(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    item: ItemRef<'_>,
    changes: Option<KnowledgeChanges>,
) -> Result<(RevisedPersonRequest, PersonRequestSpace), PersonRequestError> {
    let operation = WriteOperation::RevisePersonRequest;
    let space = check_space(write.access(), caller, space, WRITE_ROLES).await?;
    let requests = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let mut model = requests
        .locked(&space.space.id.to_string(), item)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    if Some(model.requested_by) != stored_id(&caller.person_id) {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    if model.status != "pending" {
        return Err(PersonRequestError::Decided);
    }
    if model.action == "delete" && changes.is_some() {
        return Err(super::KnowledgeInputError::NoChanges.into());
    }
    let was_outdated = refresh_snapshot(write, &mut model).await?;
    if let Some(changes) = changes {
        model.new_name = changes.name.or(model.new_name);
        model.new_summary = changes.summary.or(model.new_summary);
        model.new_content = changes.content.or(model.new_content);
    }
    model.revision = model
        .revision
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("Request revision exhausted"))?;
    model.revised_by = Some(require_stored_id(&caller.person_id)?);
    model.reviser_agent_name = caller.agent_name.clone();
    model.revised_at = Some(stored_time(now_millis()?)?);
    let number = model.number;
    let mut refs = object_refs("request", model.id, Some(model.space_id));
    refs.version = Some(model.revision);
    requests
        .update(model.into_active_model().reset_all())
        .await?;
    let result = person_request_result(
        &caller.tenant_id,
        write.handle(),
        &space.space.id.to_string(),
        ItemRef::Key(number),
    )
    .await?;
    write.record(operation, &caller.tenant_id, vec![refs]);
    Ok((
        RevisedPersonRequest {
            person_request: result,
            was_outdated,
        },
        space.into(),
    ))
}
