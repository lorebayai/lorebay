use sea_orm_migration::prelude::Table as SchemaTable;
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, text, text_null, timestamp_with_time_zone, timestamp_with_time_zone_null, uuid,
};

use super::identifiers::Space;
use super::{composite_fk, index};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[derive(DeriveIden)]
enum RenderJob {
    CreatedAt,
    FailedAt,
    FileId,
    FileKind,
    Id,
    Reason,
    RecordedAt,
    RenditionKind,
    Size,
    SpaceId,
    State,
    Table,
    TaskId,
    TenantId,
    VersionId,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(render_job()).await?;
        for entry in [
            index(
                "render_job_task_id_idx",
                RenderJob::Table,
                [RenderJob::TaskId],
            ),
            index(
                "render_job_file_id_idx",
                RenderJob::Table,
                [RenderJob::FileId],
            ),
            index(
                "render_job_tenant_id_space_id_idx",
                RenderJob::Table,
                [RenderJob::TenantId, RenderJob::SpaceId],
            ),
        ] {
            manager.create_index(entry).await?;
        }
        Ok(())
    }
}

fn render_job() -> TableCreateStatement {
    use RenderJob::*;
    let mut table = SchemaTable::create()
        .table(Table)
        .col(uuid(Id))
        .primary_key(Index::create().name("render_job_pkey").col(Id))
        .col(uuid(TenantId))
        .col(uuid(SpaceId))
        .col(uuid(TaskId))
        .col(uuid(FileId))
        .col(uuid(VersionId))
        .col(text(RenditionKind))
        .col(text(FileKind))
        .col(big_integer(Size))
        .col(text(State))
        .col(text_null(Reason))
        .col(timestamp_with_time_zone(CreatedAt))
        .col(timestamp_with_time_zone_null(RecordedAt))
        .col(timestamp_with_time_zone_null(FailedAt))
        .foreign_key(&mut composite_fk(
            "render_job_tenant_id_space_id_fkey",
            Table,
            (TenantId, SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .index(
            Index::create()
                .unique()
                .name("render_job_version_id_rendition_kind_key")
                .col(VersionId)
                .col(RenditionKind),
        )
        .index(
            Index::create()
                .unique()
                .name("render_job_tenant_id_id_key")
                .col(TenantId)
                .col(Id),
        )
        .to_owned();
    constraints(&mut table);
    table
}

fn constraints(table: &mut TableCreateStatement) {
    use RenderJob::*;
    table
        .check((
            "render_job_rendition_kind_check",
            Expr::col(RenditionKind).is_in(RENDITION_KINDS.iter().copied()),
        ))
        .check((
            "render_job_file_kind_check",
            Expr::col(FileKind).is_in(FILE_KINDS.iter().copied()),
        ))
        .check(("render_job_size_check", Expr::col(Size).gte(0)))
        .check((
            "render_job_state_check",
            Expr::col(State).is_in(["pending", "recorded", "failed"]),
        ))
        .check((
            "render_job_reason_check",
            Expr::col(Reason).is_in(["password_protected", "failed"]),
        ))
        .check((
            "render_job_state_reason_check",
            Expr::col(State)
                .eq("failed")
                .eq(Expr::col(Reason).is_not_null()),
        ))
        .check((
            "render_job_state_recorded_at_check",
            Expr::col(State)
                .eq("recorded")
                .eq(Expr::col(RecordedAt).is_not_null()),
        ))
        .check((
            "render_job_state_failed_at_check",
            Expr::col(State)
                .eq("failed")
                .eq(Expr::col(FailedAt).is_not_null()),
        ));
}

const RENDITION_KINDS: &[&str] = &[
    "still",
    "display",
    "pages",
    "text",
    "listing",
    "scriptless",
    "sprite",
    "playable",
];

const FILE_KINDS: &[&str] = &[
    "image",
    "svg",
    "markdown",
    "plain_text",
    "code",
    "json",
    "csv",
    "pdf",
    "document",
    "slides",
    "spreadsheet",
    "video",
    "audio",
    "page",
    "archive",
];
