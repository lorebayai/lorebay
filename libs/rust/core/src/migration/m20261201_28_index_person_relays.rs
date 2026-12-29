use sea_orm_migration::prelude::*;

use super::identifiers::SpaceRequestRelay as Relay;
use super::index;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_index(index(
                "space_request_relay_tenant_person_created_idx",
                Relay::Table,
                [
                    Relay::TenantId,
                    Relay::PersonId,
                    Relay::CreatedAt,
                    Relay::Id,
                ],
            ))
            .await
    }
}
