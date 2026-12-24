use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{timestamp_with_time_zone, uuid};

use super::identifiers::Space;
use super::{composite_fk, index};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for table in [hide(), dismiss()] {
            manager.create_table(table).await?;
        }
        for entry in [
            index(
                "space_setup_card_hide_space_id_idx",
                SpaceSetupCardHide::Table,
                [SpaceSetupCardHide::SpaceId],
            ),
            index(
                "space_setup_card_hide_account_id_idx",
                SpaceSetupCardHide::Table,
                [SpaceSetupCardHide::AccountId],
            ),
        ] {
            manager.create_index(entry).await?;
        }
        manager
            .create_index(index(
                "space_setup_card_dismiss_space_id_idx",
                SpaceSetupCardDismiss::Table,
                [SpaceSetupCardDismiss::SpaceId],
            ))
            .await
    }
}

#[derive(DeriveIden, Clone, Copy)]
enum SpaceSetupCardDismiss {
    DismissedAt,
    DismissedBy,
    Id,
    SpaceId,
    Table,
    TenantId,
}

#[derive(DeriveIden, Clone, Copy)]
enum SpaceSetupCardHide {
    AccountId,
    HiddenAt,
    Id,
    PersonId,
    SpaceId,
    Table,
    TenantId,
}

fn dismiss() -> TableCreateStatement {
    Table::create()
        .table(SpaceSetupCardDismiss::Table)
        .col(uuid(SpaceSetupCardDismiss::Id).primary_key())
        .col(uuid(SpaceSetupCardDismiss::TenantId))
        .col(uuid(SpaceSetupCardDismiss::SpaceId))
        .col(uuid(SpaceSetupCardDismiss::DismissedBy))
        .col(timestamp_with_time_zone(SpaceSetupCardDismiss::DismissedAt))
        .index(
            Index::create()
                .unique()
                .name("space_setup_card_dismiss_tenant_id_space_id_key")
                .col(SpaceSetupCardDismiss::TenantId)
                .col(SpaceSetupCardDismiss::SpaceId),
        )
        .foreign_key(&mut composite_fk(
            "space_setup_card_dismiss_tenant_id_space_id_fkey",
            SpaceSetupCardDismiss::Table,
            (
                SpaceSetupCardDismiss::TenantId,
                SpaceSetupCardDismiss::SpaceId,
            ),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .to_owned()
}

fn hide() -> TableCreateStatement {
    Table::create()
        .table(SpaceSetupCardHide::Table)
        .col(uuid(SpaceSetupCardHide::Id).primary_key())
        .col(uuid(SpaceSetupCardHide::TenantId))
        .col(uuid(SpaceSetupCardHide::SpaceId))
        .col(uuid(SpaceSetupCardHide::PersonId))
        .col(uuid(SpaceSetupCardHide::AccountId))
        .col(timestamp_with_time_zone(SpaceSetupCardHide::HiddenAt))
        .index(
            Index::create()
                .unique()
                .name("space_setup_card_hide_tenant_id_person_id_space_id_key")
                .col(SpaceSetupCardHide::TenantId)
                .col(SpaceSetupCardHide::PersonId)
                .col(SpaceSetupCardHide::SpaceId),
        )
        .foreign_key(&mut composite_fk(
            "space_setup_card_hide_tenant_id_space_id_fkey",
            SpaceSetupCardHide::Table,
            (SpaceSetupCardHide::TenantId, SpaceSetupCardHide::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .to_owned()
}
