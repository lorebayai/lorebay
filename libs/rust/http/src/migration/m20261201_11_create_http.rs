use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    blob, blob_null, integer, json_binary, json_binary_null, small_integer_null, text,
    timestamp_with_time_zone, timestamp_with_time_zone_null, uuid, uuid_null,
};
use sea_orm_migration::sea_orm::DbBackend;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(idempotency_run_table()).await?;
        manager
            .create_table(idempotency_item_table(manager.get_database_backend()))
            .await?;
        manager.create_table(rate_limit_table()).await?;
        manager
            .create_index(
                Index::create()
                    .name("idempotency_run_expires_at_idx")
                    .table(IdempotencyRun::Table)
                    .col(IdempotencyRun::ExpiresAt)
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("rate_limit_expires_at_idx")
                    .table(RateLimit::Table)
                    .col(RateLimit::ExpiresAt)
                    .to_owned(),
            )
            .await
    }
}

const DIGEST_BYTES: i32 = 32;
const SUCCESS_STATUS_MIN: i16 = 200;
const SUCCESS_STATUS_MAX: i16 = 299;
const CLIENT_ERROR_MIN: i16 = 400;
const CLIENT_ERROR_MAX: i16 = 499;
const CONFLICT_STATUS: i16 = 409;

fn idempotency_run_table() -> TableCreateStatement {
    Table::create()
        .table(IdempotencyRun::Table)
        .col(uuid(IdempotencyRun::Id))
        .col(text(IdempotencyRun::CallerKind))
        .col(uuid(IdempotencyRun::CallerId))
        .col(uuid(IdempotencyRun::Key))
        .col(text(IdempotencyRun::Mode))
        .col(text(IdempotencyRun::Method))
        .col(text(IdempotencyRun::Route))
        .col(uuid_null(IdempotencyRun::TenantId))
        .col(json_binary(IdempotencyRun::ObjectIds))
        .col(blob(IdempotencyRun::RequestHash))
        .col(small_integer_null(IdempotencyRun::Status))
        .col(json_binary_null(IdempotencyRun::ResultIds))
        .col(uuid_null(IdempotencyRun::ErasureEntryId))
        .col(timestamp_with_time_zone(IdempotencyRun::ReceivedAt))
        .col(timestamp_with_time_zone(IdempotencyRun::ExpiresAt))
        .primary_key(
            Index::create()
                .name("idempotency_run_pkey")
                .col(IdempotencyRun::Id),
        )
        .index(
            Index::create()
                .name("idempotency_run_caller_kind_caller_id_key_key")
                .col(IdempotencyRun::CallerKind)
                .col(IdempotencyRun::CallerId)
                .col(IdempotencyRun::Key)
                .unique(),
        )
        .check((
            "idempotency_run_caller_kind_check",
            Expr::col(IdempotencyRun::CallerKind).is_in(["account", "agent", "sign_in"]),
        ))
        .check((
            "idempotency_run_mode_check",
            Expr::col(IdempotencyRun::Mode).is_in(["bulk", "closed", "refused", "single"]),
        ))
        .check((
            "idempotency_run_method_check",
            length(IdempotencyRun::Method).between(1, 16),
        ))
        .check((
            "idempotency_run_route_check",
            length(IdempotencyRun::Route).between(1, 512),
        ))
        .check((
            "idempotency_run_request_hash_check",
            length(IdempotencyRun::RequestHash).eq(DIGEST_BYTES),
        ))
        .check((
            "idempotency_run_status_check",
            Expr::col(IdempotencyRun::Status)
                .between(SUCCESS_STATUS_MIN, SUCCESS_STATUS_MAX)
                .or(Expr::col(IdempotencyRun::Status).eq(CONFLICT_STATUS))
                .or(Expr::col(IdempotencyRun::Mode).eq("refused").and(
                    Expr::col(IdempotencyRun::Status).between(CLIENT_ERROR_MIN, CLIENT_ERROR_MAX),
                )),
        ))
        .to_owned()
}

fn idempotency_item_table(backend: DbBackend) -> TableCreateStatement {
    let constraint = "idempotency_item_run_id_fkey";
    let mut table = Table::create();
    let mut run_id = uuid(IdempotencyItem::RunId);
    if backend == DbBackend::Sqlite {
        // SeaQuery omits names when rendering SQLite table-level foreign keys.
        run_id.extra(format!(
            "CONSTRAINT {constraint} REFERENCES idempotency_run(id) ON DELETE NO ACTION"
        ));
    } else {
        table.foreign_key(
            ForeignKey::create()
                .name(constraint)
                .from(IdempotencyItem::Table, IdempotencyItem::RunId)
                .to(IdempotencyRun::Table, IdempotencyRun::Id)
                .on_delete(ForeignKeyAction::NoAction),
        );
    }

    table
        .table(IdempotencyItem::Table)
        .col(run_id)
        .col(integer(IdempotencyItem::Item))
        .col(json_binary_null(IdempotencyItem::TargetIds))
        .col(blob_null(IdempotencyItem::RequestHash))
        .col(small_integer_null(IdempotencyItem::Status))
        .col(json_binary_null(IdempotencyItem::ResultIds))
        .col(timestamp_with_time_zone(IdempotencyItem::CreatedAt))
        .col(timestamp_with_time_zone(IdempotencyItem::UpdatedAt))
        .primary_key(
            Index::create()
                .name("idempotency_item_pkey")
                .col(IdempotencyItem::RunId)
                .col(IdempotencyItem::Item),
        )
        .check((
            "idempotency_item_item_check",
            Expr::col(IdempotencyItem::Item).gte(0),
        ))
        .check((
            "idempotency_item_request_hash_check",
            Expr::col(IdempotencyItem::RequestHash)
                .is_null()
                .or(length(IdempotencyItem::RequestHash).eq(DIGEST_BYTES)),
        ))
        .check((
            "idempotency_item_status_check",
            Expr::col(IdempotencyItem::Status).between(SUCCESS_STATUS_MIN, SUCCESS_STATUS_MAX),
        ));
    table
}

fn rate_limit_table() -> TableCreateStatement {
    Table::create()
        .table(RateLimit::Table)
        .col(text(RateLimit::Key))
        .col(integer(RateLimit::Attempts))
        .col(timestamp_with_time_zone(RateLimit::WindowStartedAt))
        .col(timestamp_with_time_zone_null(RateLimit::WaitUntil))
        .col(timestamp_with_time_zone(RateLimit::ExpiresAt))
        .primary_key(Index::create().name("rate_limit_pkey").col(RateLimit::Key))
        .check((
            "rate_limit_key_check",
            length(RateLimit::Key).between(1, 256),
        ))
        .check((
            "rate_limit_attempts_check",
            Expr::col(RateLimit::Attempts).gte(0),
        ))
        .to_owned()
}

fn length(column: impl IntoColumnRef) -> Expr {
    Func::cust(Alias::new("length"))
        .arg(Expr::col(column))
        .into()
}

#[derive(DeriveIden)]
enum IdempotencyItem {
    CreatedAt,
    Item,
    RequestHash,
    ResultIds,
    RunId,
    Status,
    Table,
    TargetIds,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum IdempotencyRun {
    CallerId,
    CallerKind,
    ErasureEntryId,
    ExpiresAt,
    Id,
    Key,
    Method,
    Mode,
    ObjectIds,
    ReceivedAt,
    RequestHash,
    ResultIds,
    Route,
    Status,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum RateLimit {
    Attempts,
    ExpiresAt,
    Key,
    Table,
    WaitUntil,
    WindowStartedAt,
}
