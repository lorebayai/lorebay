use lorebay_storage::{ScopeKind, scope_has_tombstone};
use sea_orm::sea_query::{Expr, ExprTrait};
use sea_orm::{ColumnTrait, DatabaseTransaction, DbErr, EntityTrait, PaginatorTrait, QueryFilter};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::space_access::{SpaceAccessError, SpaceRole, check_space};
use super::space_rows_purge::{SpaceRows, end_space_access};
use super::spaces::{SpaceError, SpaceInputError};
use super::stored::require_stored_id;
use crate::entity::{
    space_agent_file as file, space_goal as goal, space_knowledge as knowledge, space_task as task,
};
use crate::operation::object_refs;
use crate::repository::{
    AgentArrivalRepository, AgentDepartureNoticeRepository, visible_files_query,
};
use crate::{
    CallTarget, Caller, CallerError, LibraryState, TenantError, Write, WriteOperation,
    lock_tenant_for_space_state, space_storage_in,
};

/// Shared records that will disappear when the space is deleted.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DeletePreview {
    pub goals: u64,
    pub tasks: u64,
    pub knowledge_entries: u64,
    pub files: u64,
}

/// Previews an archived space's deletion or deletes it when confirmed with its exact name.
pub async fn delete_space(
    state: &LibraryState,
    caller: &Caller,
    target: &str,
    confirm: bool,
    name: Option<&str>,
) -> Result<Uuid, SpaceError> {
    state
        .run_write(async |write| delete_space_in(write, caller, target, confirm, name).await)
        .await
}

/// Deletes an archived space in the caller's write, or returns its preview when unconfirmed.
pub async fn delete_space_in(
    write: &mut Write<'_>,
    caller: &Caller,
    target: &str,
    confirm: bool,
    name: Option<&str>,
) -> Result<Uuid, SpaceError> {
    let operation = WriteOperation::DeleteSpace;
    write
        .begin_operation(caller, operation, CallTarget::Space(target))
        .await??;
    caller.person()?;
    let caller = lock_caller(write, caller).await?;
    let space = check_space(write.access(), &caller, target, &[SpaceRole::Owner])
        .await?
        .space;
    if space.state != "archived" {
        return Err(SpaceError::NotArchived);
    }
    if !confirm {
        return Err(SpaceError::DeleteConfirm(
            space_content_counts_in(write.transaction(), space.id).await?,
        ));
    }
    if name.ok_or(SpaceInputError::Empty("name"))? != space.name {
        return Err(SpaceInputError::NameMismatch.into());
    }
    let id = space.id.to_string();
    write
        .allow_write(&caller, operation, Some(&id), None)
        .await??;
    let totals = space_storage_in(write.transaction(), &caller.tenant_id, &id).await?;
    let rows = SpaceRows::builder()
        .space_id(space.id)
        .at_millis(write.now_millis()?)
        .build();
    end_space_access(write.transaction(), &rows).await?;
    end_agent_notices(write.transaction(), space.id).await?;
    rows.erase(write, space.tenant_id).await?;
    write.record_space_deletion(
        &caller,
        vec![object_refs("space", space.id, Some(space.id))],
        totals,
    );
    Ok(space.id)
}

async fn lock_caller(write: &Write<'_>, caller: &Caller) -> Result<Caller, SpaceError> {
    let tx = write.transaction();
    if let Some(account) = &caller.account_id {
        write
            .state()
            .display_accounts()
            .lock_display_account_in_transaction(tx, require_stored_id(account)?)
            .await??;
    }
    lock_tenant_for_space_state(tx, &caller.tenant_id).await?;
    Ok(write
        .state()
        .refresh_caller(tx, caller)
        .await
        .map_err(refresh_error)?
        .ok_or(SpaceAccessError::NotFound)?)
}

fn refresh_error(error: anyhow::Error) -> SpaceError {
    match error.downcast::<CallerError>() {
        Ok(error) => error.into(),
        Err(error) => match error.downcast::<TenantError>() {
            Ok(error) => error.into(),
            Err(error) => error.into(),
        },
    }
}

async fn end_agent_notices(tx: &DatabaseTransaction, id: Uuid) -> Result<(), SpaceError> {
    AgentArrivalRepository::builder()
        .connection(tx)
        .build()
        .delete_for_space(id)
        .await?;
    AgentDepartureNoticeRepository::builder()
        .connection(tx)
        .build()
        .delete_for_space(id)
        .await?;
    Ok(())
}

async fn space_content_counts_in(
    tx: &DatabaseTransaction,
    id: Uuid,
) -> Result<DeletePreview, DbErr> {
    let goals = goal::Entity::find()
        .filter(goal::Column::SpaceId.eq(id))
        .filter(live_record(goal::Column::Id))
        .count(tx)
        .await?;
    let tasks = task::Entity::find()
        .filter(task::Column::SpaceId.eq(id))
        .filter(live_record(task::Column::Id))
        .count(tx)
        .await?;
    let knowledge_entries = knowledge::Entity::find()
        .filter(knowledge::Column::SpaceId.eq(id))
        .filter(knowledge::Column::LatestVersion.is_not_null())
        .filter(live_record(knowledge::Column::Id))
        .count(tx)
        .await?;
    let files = visible_files_query()
        .filter(file::Column::SpaceId.eq(id))
        .filter(live_record(file::Column::Id))
        .count(tx)
        .await?;
    Ok(DeletePreview::builder()
        .goals(goals)
        .tasks(tasks)
        .knowledge_entries(knowledge_entries)
        .files(files)
        .build())
}

fn live_record(id: impl ColumnTrait) -> Expr {
    scope_has_tombstone(ScopeKind::Record, id.into_expr()).not()
}
