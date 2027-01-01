use lorebay_storage::{ScopeKind, scope_has_tombstone};
use sea_orm::sea_query::{Expr, ExprTrait};
use sea_orm::{
    ColumnTrait, DatabaseTransaction, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::stored::require_stored_id;
use super::{TenantError, require_live_tenant};
use crate::entity::{space, space_agent_file, space_goal, space_knowledge, space_task};
use crate::repository::current_identity_query;
use crate::repository::visible_files_query;

/// Counts each unerased record once, including committed file links and restorable Knowledge.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TenantContentCounts {
    pub spaces: u64,
    pub goals: u64,
    pub tasks: u64,
    pub knowledge_entries: u64,
    pub files: u64,
}

/// Counts unerased content in a live tenant, including archived spaces and restorable Knowledge.
pub async fn tenant_content_counts_in(
    transaction: &DatabaseTransaction,
    tenant_id: &str,
) -> Result<TenantContentCounts, TenantError> {
    require_live_tenant(transaction, tenant_id).await?;
    let tenant = require_stored_id(tenant_id)?;
    let spaces = space::Entity::find()
        .filter(space::Column::TenantId.eq(tenant))
        .filter(scope_has_tombstone(ScopeKind::Space, space::Column::Id.into_expr()).not())
        .count(transaction)
        .await?;
    let goals = space_goal::Entity::find()
        .filter(space_goal::Column::TenantId.eq(tenant))
        .filter(live_record(
            space_goal::Column::SpaceId,
            space_goal::Column::Id,
        ))
        .count(transaction)
        .await?;
    let tasks = space_task::Entity::find()
        .filter(space_task::Column::TenantId.eq(tenant))
        .filter(live_record(
            space_task::Column::SpaceId,
            space_task::Column::Id,
        ))
        .count(transaction)
        .await?;
    let knowledge_entries = space_knowledge::Entity::find()
        .filter(space_knowledge::Column::TenantId.eq(tenant))
        .filter(space_knowledge::Column::LatestVersion.is_not_null())
        .filter(live_record(
            space_knowledge::Column::SpaceId,
            space_knowledge::Column::Id,
        ))
        .count(transaction)
        .await?;
    let files = visible_files_query()
        .filter(space_agent_file::Column::TenantId.eq(tenant))
        .count(transaction)
        .await?;
    Ok(TenantContentCounts {
        spaces,
        goals,
        tasks,
        knowledge_entries,
        files,
    })
}

fn live_record(space: impl ColumnTrait, id: impl ColumnTrait) -> Expr {
    scope_has_tombstone(ScopeKind::Space, space.into_expr())
        .not()
        .and(scope_has_tombstone(ScopeKind::Record, id.into_expr()).not())
}

/// Lists the IDs, current slugs and names of unerased spaces, including archived spaces.
pub async fn live_space_names_in(
    transaction: &DatabaseTransaction,
    tenant: Uuid,
) -> Result<Vec<(Uuid, String, String)>, TenantError> {
    Ok(current_identity_query()
        .filter(space::Column::TenantId.eq(tenant))
        .filter(scope_has_tombstone(ScopeKind::Space, space::Column::Id.into_expr()).not())
        .order_by_asc(space::Column::Name)
        .order_by_asc(space::Column::Id)
        .into_tuple()
        .all(transaction)
        .await?)
}
