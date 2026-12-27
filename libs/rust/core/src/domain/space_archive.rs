use chrono::DateTime;
use sea_orm::{IntoActiveModel, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_departure::SpaceDeparture;
use super::space_access::{AuthorizedSpace, SpaceRole, check_space};
use super::spaces::{Space, SpaceError, build_space, person_for};
use super::stored::{require_stored_id, stored_time};
use crate::operation::object_refs;
use crate::repository::{MemberRepository, SpaceRepository};
use crate::{CallTarget, Caller, LibraryState, Write, WriteOperation, lock_tenant_for_space_state};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ArchivePreview {
    pub agents_disconnected: u64,
    pub tasks_canceled: u64,
    pub planned_tasks_returned: u64,
    pub requests_withdrawn: u64,
    pub goals_frozen: u64,
}

/// Previews an archive or ends the space's agents, work, and open requests in one write.
pub async fn archive_space(
    state: &LibraryState,
    caller: &Caller,
    target: &str,
    confirm: bool,
) -> Result<Space, SpaceError> {
    state
        .run_retrying_write(async |write| archive_space_in(write, caller, target, confirm).await)
        .await
}

pub async fn archive_space_in(
    write: &mut Write<'_>,
    caller: &Caller,
    target: &str,
    confirm: bool,
) -> Result<Space, SpaceError> {
    let mut authorized =
        lock_space_state(write, caller, target, WriteOperation::ArchiveSpace).await?;
    let id = authorized.space.id;
    if authorized.space.state == "archived" {
        write.finish_without_record();
        return read_result(write, caller, authorized).await;
    }
    let now = write.now_millis()?;
    let at = DateTime::from_timestamp_millis(now)
        .ok_or_else(|| anyhow::anyhow!("Invalid archive time"))?;
    let mut plan = SpaceDeparture::read(
        write.transaction(),
        id,
        write.state().settings().core.texts.reason,
    )
    .await
    .map_err(anyhow::Error::from)?;
    if !confirm {
        return Err(SpaceError::ArchiveConfirm(plan.preview(write, id).await?));
    }
    plan.lock(
        write.transaction(),
        write.state().settings().core.texts.reason,
    )
    .await?;
    let effects = plan.end(write, caller, at, &authorized.space.name).await?;
    let mut model = authorized.space.into_active_model();
    model.state = Set("archived".into());
    model.archived_by = Set(Some(require_stored_id(caller.person_id())?));
    model.archived_at = Set(Some(stored_time(now)?));
    model.join_code = Set(Uuid::now_v7().simple().to_string());
    model.updated_at = Set(stored_time(now)?);
    authorized.space = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    write.record(
        WriteOperation::ArchiveSpace,
        &caller.tenant_id,
        vec![object_refs("space", id, Some(id))],
    );
    write.record_departure(&effects)?;
    read_result(write, caller, authorized).await
}

/// Restores writes with a fresh join code while preserving ended work and memberships.
pub async fn restore_space(
    state: &LibraryState,
    caller: &Caller,
    target: &str,
) -> Result<Space, SpaceError> {
    state
        .run_retrying_write(async |write| restore_space_in(write, caller, target).await)
        .await
}

pub async fn restore_space_in(
    write: &mut Write<'_>,
    caller: &Caller,
    target: &str,
) -> Result<Space, SpaceError> {
    let mut authorized =
        lock_space_state(write, caller, target, WriteOperation::RestoreSpace).await?;
    if authorized.space.state == "active" {
        write.finish_without_record();
        return read_result(write, caller, authorized).await;
    }
    let id = authorized.space.id;
    write.allow_space_restore(caller, &id.to_string()).await??;
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .clear_archive_cause(id)
        .await?;
    let mut model = authorized.space.into_active_model();
    model.state = Set("active".into());
    model.archived_by = Set(None);
    model.archived_at = Set(None);
    model.join_code = Set(Uuid::now_v7().simple().to_string());
    model.updated_at = Set(stored_time(write.now_millis()?)?);
    authorized.space = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    write.record(
        WriteOperation::RestoreSpace,
        &caller.tenant_id,
        vec![object_refs("space", id, Some(id))],
    );
    read_result(write, caller, authorized).await
}

async fn lock_space_state(
    write: &mut Write<'_>,
    caller: &Caller,
    target: &str,
    operation: WriteOperation,
) -> Result<AuthorizedSpace, SpaceError> {
    write
        .begin_operation(caller, operation, CallTarget::Space(target))
        .await??;
    caller.person()?;
    lock_tenant_for_space_state(write.transaction(), &caller.tenant_id).await?;
    Ok(check_space(write.access(), caller, target, &[SpaceRole::Owner]).await?)
}

async fn read_result(
    write: &Write<'_>,
    caller: &Caller,
    space: AuthorizedSpace,
) -> Result<Space, SpaceError> {
    let person = person_for(write.handle(), caller).await?;
    build_space(
        write.transaction(),
        write.state().settings(),
        &caller.tenant_id,
        space,
        person,
    )
    .await
}
