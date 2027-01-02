use sea_orm_migration::prelude::Table as SchemaTable;
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, boolean, integer_null, json_binary_null, small_integer, text,
    text_null, timestamp_with_time_zone, timestamp_with_time_zone_null, uuid, uuid_null,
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
        create_trim_tables(manager).await?;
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

#[derive(DeriveIden)]
enum TrimPlan {
    Bytes,
    Count,
    CreatedAt,
    DiscardAt,
    ExpiresAt,
    Id,
    LeadAccountId,
    LeadPersonId,
    More,
    Newest,
    Protected,
    SpaceId,
    State,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum TrimPlanVersion {
    PlanId,
    Position,
    Table,
    TenantId,
    VersionId,
}

#[derive(DeriveIden)]
enum TrimRun {
    AskedBy,
    BytesDeleted,
    ClaimId,
    ClaimedUntil,
    Cursor,
    EndedAt,
    Id,
    LeadAccountId,
    LeadPersonId,
    PlanId,
    Reason,
    RequestId,
    SpaceId,
    StartedAt,
    State,
    StopCode,
    Table,
    TenantId,
    VersionsDeleted,
    VersionsKept,
}

async fn create_trim_tables(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager.create_table(trim_plan()).await?;
    manager.create_table(trim_plan_version()).await?;
    manager.create_table(trim_run()).await?;
    manager
        .create_index(super::index(
            "trim_run_tenant_id_space_id_started_at_idx",
            TrimRun::Table,
            [TrimRun::TenantId, TrimRun::SpaceId, TrimRun::StartedAt],
        ))
        .await?;
    manager
        .create_index(
            Index::create()
                .name("trim_plan_unstarted_key")
                .table(TrimPlan::Table)
                .col(TrimPlan::SpaceId)
                .col(TrimPlan::LeadPersonId)
                .unique()
                .and_where(Expr::col(TrimPlan::State).eq("unstarted"))
                .to_owned(),
        )
        .await?;
    manager
        .create_index(
            Index::create()
                .name("trim_run_running_key")
                .table(TrimRun::Table)
                .col(TrimRun::SpaceId)
                .unique()
                .and_where(Expr::col(TrimRun::State).eq("running"))
                .to_owned(),
        )
        .await?;
    Ok(())
}

fn trim_plan() -> TableCreateStatement {
    use TrimPlan::*;
    SchemaTable::create()
        .table(Table)
        .col(uuid(Id).primary_key())
        .col(uuid(TenantId))
        .col(uuid(SpaceId))
        .col(uuid(LeadPersonId))
        .col(uuid(LeadAccountId))
        .col(text(State))
        .col(big_integer(Count))
        .col(big_integer(Bytes))
        .col(big_integer(Newest).default(0))
        .col(big_integer(Protected).default(0))
        .col(boolean(More))
        .col(timestamp_with_time_zone(CreatedAt))
        .col(timestamp_with_time_zone(ExpiresAt))
        .col(timestamp_with_time_zone_null(DiscardAt))
        .check((
            "trim_plan_state_check",
            Expr::col(State).is_in(["unstarted", "started", "replaced"]),
        ))
        .check((
            "trim_plan_count_check",
            Expr::col(Count).between(0, 100_000),
        ))
        .check(("trim_plan_bytes_check", Expr::col(Bytes).gte(0)))
        .check(("trim_plan_newest_check", Expr::col(Newest).gte(0)))
        .check(("trim_plan_protected_check", Expr::col(Protected).gte(0)))
        .foreign_key(&mut composite_fk(
            "trim_plan_space_fkey",
            Table,
            (TenantId, SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .index(
            Index::create()
                .unique()
                .name("trim_plan_tenant_id_id_key")
                .col(TenantId)
                .col(Id),
        )
        .to_owned()
}

fn trim_plan_version() -> TableCreateStatement {
    use TrimPlanVersion::*;
    SchemaTable::create()
        .table(Table)
        .col(uuid(TenantId))
        .col(uuid(PlanId))
        .col(big_integer(Position))
        .col(uuid(VersionId))
        .primary_key(
            Index::create()
                .name("trim_plan_version_pkey")
                .col(PlanId)
                .col(Position),
        )
        .check((
            "trim_plan_version_position_check",
            Expr::col(Position).gte(0),
        ))
        .foreign_key(&mut composite_fk(
            "trim_plan_version_plan_fkey",
            Table,
            (TenantId, PlanId),
            TrimPlan::Table,
            (TrimPlan::TenantId, TrimPlan::Id),
        ))
        .to_owned()
}

fn trim_run() -> TableCreateStatement {
    use TrimRun::*;
    let mut table = SchemaTable::create()
        .table(Table)
        .col(uuid(Id).primary_key())
        .col(uuid(PlanId).unique_key())
        .col(uuid(TenantId))
        .col(uuid(SpaceId))
        .col(uuid(LeadPersonId))
        .col(uuid(LeadAccountId))
        .col(text(Reason))
        .col(uuid_null(RequestId))
        .col(uuid_null(AskedBy))
        .col(text(State))
        .col(text_null(StopCode))
        .col(big_integer(Cursor).default(0))
        .col(big_integer(VersionsDeleted).default(0))
        .col(big_integer(BytesDeleted).default(0))
        .col(big_integer(VersionsKept).default(0))
        .col(uuid_null(ClaimId))
        .col(timestamp_with_time_zone_null(ClaimedUntil))
        .col(timestamp_with_time_zone(StartedAt))
        .col(timestamp_with_time_zone_null(EndedAt))
        .foreign_key(&mut composite_fk(
            "trim_run_plan_fkey",
            Table,
            (TenantId, PlanId),
            TrimPlan::Table,
            (TrimPlan::TenantId, TrimPlan::Id),
        ))
        .to_owned();
    trim_run_constraints(&mut table);
    table
}

fn trim_run_constraints(table: &mut TableCreateStatement) {
    use TrimRun::*;
    table
        .check(("trim_run_reason_check", length(Reason).between(1, 100_000)))
        .check((
            "trim_run_state_check",
            Expr::col(State).is_in(["running", "done", "stopped"]),
        ))
        .check((
            "trim_run_approval_check",
            Expr::col(RequestId)
                .is_null()
                .eq(Expr::col(AskedBy).is_null()),
        ))
        .check((
            "trim_run_claim_check",
            Expr::col(ClaimId)
                .is_null()
                .eq(Expr::col(ClaimedUntil).is_null()),
        ))
        .check((
            "trim_run_ended_check",
            Expr::col(State)
                .eq("running")
                .eq(Expr::col(EndedAt).is_null()),
        ))
        .check((
            "trim_run_stop_check",
            Expr::col(State)
                .eq("stopped")
                .eq(Expr::col(StopCode).is_not_null()),
        ))
        .check((
            "trim_run_counts_check",
            Expr::col(Cursor)
                .gte(0)
                .and(Expr::col(VersionsDeleted).gte(0))
                .and(Expr::col(VersionsKept).gte(0))
                .and(Expr::col(BytesDeleted).gte(0)),
        ));
}
