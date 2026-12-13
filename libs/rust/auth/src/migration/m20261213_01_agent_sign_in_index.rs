use sea_orm_migration::prelude::*;

use super::identifiers::AgentSignIn;
use super::index;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_index(index(
                "agent_sign_in_account_tenant_id_idx",
                AgentSignIn::Table,
                [
                    AgentSignIn::AccountId,
                    AgentSignIn::TenantId,
                    AgentSignIn::Id,
                ],
            ))
            .await
    }
}
