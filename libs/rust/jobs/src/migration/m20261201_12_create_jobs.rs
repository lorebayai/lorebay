use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{integer, text, timestamp_with_time_zone};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(JobLease::Table)
                    .col(text(JobLease::Job))
                    .col(integer(JobLease::LockClass))
                    .col(integer(JobLease::LockKey))
                    .col(timestamp_with_time_zone(JobLease::CreatedAt))
                    .primary_key(Index::create().name("job_lease_pkey").col(JobLease::Job))
                    .index(
                        Index::create()
                            .name("job_lease_lock_class_lock_key_key")
                            .col(JobLease::LockClass)
                            .col(JobLease::LockKey)
                            .unique(),
                    )
                    .check(("job_lease_job_check", length(JobLease::Job).between(1, 128)))
                    .to_owned(),
            )
            .await?;
        manager
            .create_table(
                Table::create()
                    .table(JobCursor::Table)
                    .col(text(JobCursor::Name))
                    .col(text(JobCursor::Position))
                    .col(timestamp_with_time_zone(JobCursor::CreatedAt))
                    .col(timestamp_with_time_zone(JobCursor::UpdatedAt))
                    .primary_key(Index::create().name("job_cursor_pkey").col(JobCursor::Name))
                    .check((
                        "job_cursor_name_check",
                        length(JobCursor::Name).between(1, 128),
                    ))
                    .check((
                        "job_cursor_position_check",
                        length(JobCursor::Position).lte(1024),
                    ))
                    .to_owned(),
            )
            .await
    }
}

fn length(column: impl IntoColumnRef) -> Expr {
    Func::cust(Alias::new("length"))
        .arg(Expr::col(column))
        .into()
}

#[derive(DeriveIden)]
enum JobCursor {
    CreatedAt,
    Name,
    Position,
    Table,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum JobLease {
    CreatedAt,
    Job,
    LockClass,
    LockKey,
    Table,
}
