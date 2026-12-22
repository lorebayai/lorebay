use sea_orm_migration::prelude::Table as SchemaTable;
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{text, timestamp_with_time_zone, uuid};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(preview_grant()).await?;
        for (name, columns) in [
            (
                "preview_grant_tenant_id_space_id_idx",
                vec![PreviewGrant::TenantId, PreviewGrant::SpaceId],
            ),
            ("preview_grant_space_id_idx", vec![PreviewGrant::SpaceId]),
            ("preview_grant_task_id_idx", vec![PreviewGrant::TaskId]),
            ("preview_grant_file_id_idx", vec![PreviewGrant::FileId]),
            (
                "preview_grant_version_id_idx",
                vec![PreviewGrant::VersionId],
            ),
            (
                "preview_grant_account_id_idx",
                vec![PreviewGrant::AccountId],
            ),
            (
                "preview_grant_expires_at_idx",
                vec![PreviewGrant::ExpiresAt],
            ),
        ] {
            let mut index = Index::create();
            index.name(name).table(PreviewGrant::Table);
            for column in columns {
                index.col(column);
            }
            manager.create_index(index).await?;
        }
        Ok(())
    }
}

fn preview_grant() -> TableCreateStatement {
    use PreviewGrant::*;
    SchemaTable::create()
        .table(Table)
        .col(uuid(Id))
        .primary_key(Index::create().name("preview_grant_pkey").col(Id))
        .col(uuid(TenantId))
        .col(uuid(SpaceId))
        .col(uuid(TaskId))
        .col(uuid(FileId))
        .col(uuid(VersionId))
        .col(uuid(PersonId))
        .col(uuid(PersonSignInId))
        .col(uuid(AccountId))
        .col(text(Purpose))
        .col(timestamp_with_time_zone(CreatedAt))
        .col(timestamp_with_time_zone(UpdatedAt))
        .col(timestamp_with_time_zone(ExpiresAt))
        .check((
            "preview_grant_purpose_check",
            Expr::col(Purpose).is_in(["rendition", "media", "frame", "tab"]),
        ))
        .to_owned()
}

#[derive(Clone, Copy, DeriveIden)]
enum PreviewGrant {
    AccountId,
    CreatedAt,
    ExpiresAt,
    FileId,
    Id,
    PersonId,
    PersonSignInId,
    Purpose,
    SpaceId,
    Table,
    TaskId,
    TenantId,
    UpdatedAt,
    VersionId,
}
