use sea_orm_migration::prelude::*;

use super::identifiers::SpaceTask;
use super::index;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for (name, link) in [
            ("space_task_tenant_space_parent_idx", SpaceTask::ParentId),
            ("space_task_tenant_space_cancel_of_idx", SpaceTask::CancelOf),
        ] {
            let mut scoped = index(
                name,
                SpaceTask::Table,
                [SpaceTask::TenantId, SpaceTask::SpaceId, link],
            );
            scoped.cond_where(Expr::col(link).is_not_null());
            manager.create_index(scoped).await?;
        }
        Ok(())
    }
}
