use lorebay_storage::{Scope as ErasureScope, ScopeKind};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::OnConflict;
use sea_orm::{ColumnTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter, QueryOrder, Set};
use uuid::Uuid;

use super::display_caller::{guard_display_scopes, lock_display_caller};
use super::id::primary_key;
use super::stored::{require_stored_id, stored_time};
use crate::entity::space_connect_tool as connect_tool;
use crate::{
    CallTarget, Caller, CallerError, JOIN_PROMPT_TOOLS, LibraryState, SpaceAccessError, Write,
    WriteOperation,
};

/// The served tool the person last named in this tenant.
pub(super) async fn last_named_tool(
    tx: &DatabaseTransaction,
    caller: &Caller,
) -> Result<Option<String>, DbErr> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let person = require_stored_id(caller.person_id())?;
    let row = connect_tool::Entity::find()
        .filter(connect_tool::Column::TenantId.eq(tenant))
        .filter(connect_tool::Column::PersonId.eq(person))
        .order_by_desc(connect_tool::Column::UpdatedAt)
        .order_by_asc(connect_tool::Column::Tool)
        .one(tx)
        .await?;
    Ok(row
        .map(|row| row.tool)
        .filter(|tool| JOIN_PROMPT_TOOLS.contains(&tool.as_str())))
}

/// Keeps `tool` as the one the person last named.
pub(super) async fn name_connect_tool(
    state: &LibraryState,
    caller: &Caller,
    tool: &str,
) -> Result<(), SpaceAccessError> {
    state
        .run_retrying_write(async |write| name_connect_tool_in(write, caller, tool).await)
        .await
}

async fn name_connect_tool_in(
    write: &mut Write<'_>,
    caller: &Caller,
    tool: &str,
) -> Result<(), SpaceAccessError> {
    write
        .begin_operation(caller, WriteOperation::ChangeConnectTool, CallTarget::None)
        .await??;
    let tenant = require_stored_id(&caller.tenant_id)?;
    let person = require_stored_id(caller.person_id())?;
    let account = require_stored_id(
        caller
            .account_id
            .as_deref()
            .ok_or(CallerError::AccountDeleted)?,
    )?;
    let now = stored_time(write.now_millis()?)?;
    let (state, tx) = (write.state(), write.transaction());
    if !lock_display_caller::<SpaceAccessError>(state, tx, caller, account).await? {
        return Err(SpaceAccessError::NotFound);
    }
    upsert(tx, (tenant, person, account), tool, now).await?;
    let scopes = [
        ErasureScope {
            kind: ScopeKind::Account,
            id: account,
        },
        ErasureScope {
            kind: ScopeKind::Tenant,
            id: tenant,
        },
    ];
    if !guard_display_scopes::<SpaceAccessError>(tx, &scopes).await? {
        return Err(SpaceAccessError::NotFound);
    }
    write.finish_without_record();
    Ok(())
}

/// The first naming keeps its time; a later one moves only the latest.
async fn upsert(
    tx: &DatabaseTransaction,
    (tenant, person, account): (Uuid, Uuid, Uuid),
    tool: &str,
    now: DateTimeWithTimeZone,
) -> Result<(), DbErr> {
    connect_tool::Entity::insert(connect_tool::ActiveModel {
        id: Set(primary_key()),
        tenant_id: Set(tenant),
        person_id: Set(person),
        account_id: Set(account),
        tool: Set(tool.to_owned()),
        created_at: Set(now),
        updated_at: Set(now),
    })
    .on_conflict(
        OnConflict::columns([
            connect_tool::Column::TenantId,
            connect_tool::Column::PersonId,
            connect_tool::Column::Tool,
        ])
        .update_column(connect_tool::Column::UpdatedAt)
        .to_owned(),
    )
    .exec_without_returning(tx)
    .await?;
    Ok(())
}
