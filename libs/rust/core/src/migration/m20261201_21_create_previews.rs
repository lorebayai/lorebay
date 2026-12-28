use sea_orm_migration::prelude::Table as SchemaTable;
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, integer_null, json_binary_null, small_integer, text, text_null,
    timestamp_with_time_zone, timestamp_with_time_zone_null, uuid, uuid_null,
};

use super::identifiers::Space;
use super::{composite_fk, index, length};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[derive(DeriveIden)]
enum RenderJob {
    AgentSessionKey,
    AgentSignInId,
    AttemptId,
    Attempts,
    Channel,
    ClaimedUntil,
    CreatedAt,
    Facts,
    FailedAt,
    FileId,
    FileKind,
    GrantHash,
    Id,
    Location,
    Parts,
    PersonSignInId,
    Reason,
    RecordId,
    RecordedAt,
    RenditionKind,
    RenditionSize,
    Size,
    SpaceId,
    State,
    Table,
    TenantId,
    UpdatedAt,
    VersionId,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(render_job()).await?;
        for entry in [
            index(
                "render_job_record_id_idx",
                RenderJob::Table,
                [RenderJob::RecordId],
            ),
            index(
                "render_job_file_id_idx",
                RenderJob::Table,
                [RenderJob::FileId],
            ),
            index(
                "render_job_space_id_idx",
                RenderJob::Table,
                [RenderJob::SpaceId],
            ),
            index(
                "render_job_tenant_id_space_id_idx",
                RenderJob::Table,
                [RenderJob::TenantId, RenderJob::SpaceId],
            ),
            index(
                "render_job_state_created_at_idx",
                RenderJob::Table,
                [RenderJob::State, RenderJob::CreatedAt],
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
        .col(uuid(RecordId))
        .col(uuid(FileId))
        .col(uuid(VersionId))
        .col(text(RenditionKind))
        .col(text(FileKind))
        .col(big_integer(Size))
        .col(text(State))
        .col(text_null(Reason))
        .col(small_integer(Attempts).default(0))
        .col(uuid_null(AttemptId))
        .col(text_null(Location))
        .col(text_null(GrantHash))
        .col(timestamp_with_time_zone_null(ClaimedUntil))
        .col(uuid_null(AgentSignInId))
        .col(uuid_null(PersonSignInId))
        .col(text_null(AgentSessionKey))
        .col(text_null(Channel))
        .col(big_integer_null(RenditionSize))
        .col(integer_null(Parts))
        .col(json_binary_null(Facts))
        .col(timestamp_with_time_zone(CreatedAt))
        .col(timestamp_with_time_zone(UpdatedAt))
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
    attempt_constraints(&mut table);
    attempt_keys(&mut table);
    table
}

fn attempt_keys(table: &mut TableCreateStatement) {
    use RenderJob::*;
    for (name, column) in [
        ("render_job_location_key", Location),
        ("render_job_attempt_id_key", AttemptId),
    ] {
        table.index(Index::create().unique().name(name).col(column));
    }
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
            Expr::col(Reason).is_in(["password_protected", "failed", "no_preview"]),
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

fn attempt_constraints(table: &mut TableCreateStatement) {
    use RenderJob::*;
    table
        .check((
            "render_job_attempts_check",
            Expr::col(Attempts).between(0, 10),
        ))
        .check((
            "render_job_attempt_id_location_check",
            Expr::col(AttemptId)
                .is_null()
                .eq(Expr::col(Location).is_null()),
        ))
        .check((
            "render_job_attempt_id_grant_hash_check",
            Expr::col(AttemptId)
                .is_null()
                .eq(Expr::col(GrantHash).is_null()),
        ))
        .check(("render_job_grant_hash_check", length(GrantHash).eq(64)))
        .check((
            "render_job_claimed_until_state_check",
            Expr::col(ClaimedUntil)
                .is_null()
                .or(Expr::col(State).eq("pending")),
        ))
        .check((
            "render_job_state_rendition_size_check",
            Expr::col(State)
                .eq("recorded")
                .eq(Expr::col(RenditionSize).is_not_null()),
        ))
        .check((
            "render_job_state_parts_check",
            Expr::col(State)
                .eq("recorded")
                .eq(Expr::col(Parts).is_not_null()),
        ))
        .check((
            "render_job_state_facts_check",
            Expr::col(State)
                .eq("recorded")
                .eq(Expr::col(Facts).is_not_null()),
        ))
        .check((
            "render_job_rendition_size_check",
            Expr::col(RenditionSize).gte(0),
        ))
        .check(("render_job_parts_check", Expr::col(Parts).gte(0)))
        .check((
            "render_job_agent_session_key_check",
            Expr::col(AgentSessionKey)
                .is_null()
                .or(length(AgentSessionKey).lte(256)),
        ))
        .check(extract_caller_constraint());
}

fn extract_caller_constraint() -> (&'static str, Cond) {
    use RenderJob::*;
    let none = Cond::all()
        .add(Expr::col(RenditionKind).ne("extract"))
        .add(Expr::col(AgentSignInId).is_null())
        .add(Expr::col(PersonSignInId).is_null())
        .add(Expr::col(AgentSessionKey).is_null())
        .add(Expr::col(Channel).is_null());
    let agent = Cond::all()
        .add(Expr::col(RenditionKind).eq("extract"))
        .add(Expr::col(AgentSignInId).is_not_null())
        .add(Expr::col(PersonSignInId).is_null())
        .add(
            Expr::col(Channel)
                .is_null()
                .or(Expr::col(Channel).is_in(["web_api", "mcp"])),
        );
    let person = Cond::all()
        .add(Expr::col(RenditionKind).eq("extract"))
        .add(Expr::col(PersonSignInId).is_not_null())
        .add(Expr::col(AgentSignInId).is_null())
        .add(Expr::col(AgentSessionKey).is_null())
        .add(
            Expr::col(Channel)
                .is_null()
                .or(Expr::col(Channel).is_in(["web", "cli"])),
        );
    (
        "render_job_extract_caller_check",
        Cond::any().add(none).add(agent).add(person),
    )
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
    "extract",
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
