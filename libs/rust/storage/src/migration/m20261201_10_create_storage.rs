use sea_orm_migration::prelude::*;

use crate::erasure::database_now;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(scope_keys_table()).await?;
        for (name, column) in [
            (
                "scope_keys_tenant_id_scope_kind_scope_id_idx",
                ScopeKeys::TenantId,
            ),
            (
                "scope_keys_space_id_scope_kind_scope_id_idx",
                ScopeKeys::SpaceId,
            ),
        ] {
            manager
                .create_index(
                    Index::create()
                        .name(name)
                        .table(ScopeKeys::Table)
                        .col(column)
                        .col(ScopeKeys::ScopeKind)
                        .col(ScopeKeys::ScopeId)
                        .to_owned(),
                )
                .await?;
        }
        manager
            .create_index(
                Index::create()
                    .name("scope_keys_parent_kind_parent_id_idx")
                    .table(ScopeKeys::Table)
                    .col(ScopeKeys::ParentKind)
                    .col(ScopeKeys::ParentId)
                    .to_owned(),
            )
            .await?;
        manager.create_table(entries_table()).await?;
        manager.create_table(tombstones_table()).await?;
        manager.create_table(purge_table()).await?;
        for index in erasure_indexes() {
            manager.create_index(index).await?;
        }
        manager.create_table(journal_mark_table()).await?;
        seed_journal_mark(manager).await?;
        Ok(())
    }
}

const SCOPE_KINDS: [&str; 7] = [
    "account", "export", "file", "record", "space", "tenant", "version",
];
const TOMBSTONE_KINDS: [&str; 7] = [
    "account",
    "file",
    "personal_context",
    "record",
    "space",
    "tenant",
    "version",
];
const PURGE_KINDS: [&str; 8] = [
    "account",
    "file",
    "location",
    "personal_context",
    "record",
    "space",
    "tenant",
    "version",
];
const CAUSES: [&str; 3] = ["deletion", "erasure", "removal"];

#[derive(DeriveIden)]
enum ErasureEntries {
    CreatedAt,
    Id,
    JournaledAt,
    Parts,
    Table,
}

#[derive(DeriveIden)]
enum ErasureJournalMark {
    CreatedAt,
    Id,
    Mark,
    Table,
    TombstoneCutoff,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum ErasureTombstones {
    Cause,
    Class,
    CoversRecordId,
    CreatedAt,
    EntryId,
    Id,
    ScopeId,
    ScopeKind,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum PurgeRows {
    Attempts,
    Cause,
    Claim,
    ClaimedUntil,
    Class,
    CreatedAt,
    DoneAt,
    DueAt,
    Function,
    Id,
    KeyFrom,
    KeyTo,
    Location,
    ParentId,
    Progress,
    ScopeId,
    ScopeKind,
    Table,
    TombstoneId,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum ScopeKeys {
    CreatedAt,
    MasterKeyId,
    ParentId,
    ParentKind,
    ScopeId,
    ScopeKind,
    SpaceId,
    Table,
    TenantId,
    UpdatedAt,
    WrappedKey,
}

fn scope_keys_table() -> TableCreateStatement {
    Table::create()
        .table(ScopeKeys::Table)
        .col(ColumnDef::new(ScopeKeys::ScopeKind).text().not_null())
        .col(ColumnDef::new(ScopeKeys::ScopeId).uuid().not_null())
        .col(ColumnDef::new(ScopeKeys::ParentKind).text())
        .col(ColumnDef::new(ScopeKeys::ParentId).uuid())
        .col(ColumnDef::new(ScopeKeys::TenantId).uuid())
        .col(ColumnDef::new(ScopeKeys::SpaceId).uuid())
        .col(ColumnDef::new(ScopeKeys::WrappedKey).blob())
        .col(ColumnDef::new(ScopeKeys::MasterKeyId).uuid())
        .col(
            ColumnDef::new(ScopeKeys::CreatedAt)
                .timestamp_with_time_zone()
                .not_null(),
        )
        .col(
            ColumnDef::new(ScopeKeys::UpdatedAt)
                .timestamp_with_time_zone()
                .not_null(),
        )
        .primary_key(
            Index::create()
                .name("scope_keys_pkey")
                .col(ScopeKeys::ScopeKind)
                .col(ScopeKeys::ScopeId),
        )
        .check((
            Alias::new("scope_keys_scope_kind_check"),
            Expr::col(ScopeKeys::ScopeKind).is_in(SCOPE_KINDS),
        ))
        .check((
            Alias::new("scope_keys_parent_kind_check"),
            Expr::col(ScopeKeys::ParentKind).is_in(SCOPE_KINDS),
        ))
        .check((
            Alias::new("scope_keys_parent_check"),
            Expr::col(ScopeKeys::ParentKind)
                .is_null()
                .and(Expr::col(ScopeKeys::ParentId).is_null())
                .or(Expr::col(ScopeKeys::ParentKind)
                    .is_not_null()
                    .and(Expr::col(ScopeKeys::ParentId).is_not_null())),
        ))
        .to_owned()
}

fn entries_table() -> TableCreateStatement {
    Table::create()
        .table(ErasureEntries::Table)
        .col(ColumnDef::new(ErasureEntries::Id).uuid().not_null())
        .primary_key(
            Index::create()
                .name("erasure_entries_pkey")
                .col(ErasureEntries::Id),
        )
        .col(
            ColumnDef::new(ErasureEntries::Parts)
                .json_binary()
                .not_null(),
        )
        .col(ColumnDef::new(ErasureEntries::JournaledAt).timestamp_with_time_zone())
        .col(
            ColumnDef::new(ErasureEntries::CreatedAt)
                .timestamp_with_time_zone()
                .not_null(),
        )
        .to_owned()
}

fn journal_mark_table() -> TableCreateStatement {
    use ErasureJournalMark as M;
    Table::create()
        .table(M::Table)
        .col(ColumnDef::new(M::Id).boolean().not_null())
        .primary_key(Index::create().name("erasure_journal_mark_pkey").col(M::Id))
        .col(
            ColumnDef::new(M::Mark)
                .timestamp_with_time_zone()
                .not_null(),
        )
        .col(
            ColumnDef::new(M::CreatedAt)
                .timestamp_with_time_zone()
                .not_null(),
        )
        .col(
            ColumnDef::new(M::UpdatedAt)
                .timestamp_with_time_zone()
                .not_null(),
        )
        .col(ColumnDef::new(M::TombstoneCutoff).timestamp_with_time_zone())
        .check((
            Alias::new("erasure_journal_mark_id_check"),
            Expr::col(M::Id).eq(true),
        ))
        .to_owned()
}

async fn seed_journal_mark(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    use ErasureJournalMark as M;
    let db = manager.get_connection();
    let now = database_now(db).await?;
    db.execute(
        Query::insert()
            .into_table(M::Table)
            .columns([M::Id, M::Mark, M::CreatedAt, M::UpdatedAt])
            .values_panic([true.into(), now.into(), now.into(), now.into()]),
    )
    .await?;
    Ok(())
}

fn tombstones_table() -> TableCreateStatement {
    Table::create()
        .table(ErasureTombstones::Table)
        .col(ColumnDef::new(ErasureTombstones::Id).uuid().not_null())
        .primary_key(
            Index::create()
                .name("erasure_tombstones_pkey")
                .col(ErasureTombstones::Id),
        )
        .col(ColumnDef::new(ErasureTombstones::EntryId).uuid().not_null())
        .col(ColumnDef::new(ErasureTombstones::TenantId).uuid())
        .col(ColumnDef::new(ErasureTombstones::CoversRecordId).uuid())
        .col(
            ColumnDef::new(ErasureTombstones::ScopeKind)
                .text()
                .not_null(),
        )
        .col(ColumnDef::new(ErasureTombstones::ScopeId).uuid().not_null())
        .col(ColumnDef::new(ErasureTombstones::Class).text().not_null())
        .col(ColumnDef::new(ErasureTombstones::Cause).text().not_null())
        .col(
            ColumnDef::new(ErasureTombstones::CreatedAt)
                .timestamp_with_time_zone()
                .not_null(),
        )
        .check((
            Alias::new("erasure_tombstones_scope_kind_check"),
            Expr::col(ErasureTombstones::ScopeKind).is_in(TOMBSTONE_KINDS),
        ))
        .check((
            Alias::new("erasure_tombstones_class_check"),
            Expr::col(ErasureTombstones::Class).is_in(["day", "hour"]),
        ))
        .check((
            Alias::new("erasure_tombstones_cause_check"),
            Expr::col(ErasureTombstones::Cause).is_in(CAUSES),
        ))
        .to_owned()
}

fn purge_table() -> TableCreateStatement {
    Table::create()
        .table(PurgeRows::Table)
        .col(ColumnDef::new(PurgeRows::Id).uuid().not_null())
        .primary_key(Index::create().name("purge_rows_pkey").col(PurgeRows::Id))
        .col(ColumnDef::new(PurgeRows::ScopeKind).text().not_null())
        .col(ColumnDef::new(PurgeRows::ScopeId).uuid())
        .col(ColumnDef::new(PurgeRows::ParentId).uuid())
        .col(ColumnDef::new(PurgeRows::Class).text().not_null())
        .col(ColumnDef::new(PurgeRows::Location).text())
        .col(ColumnDef::new(PurgeRows::KeyFrom).text())
        .col(ColumnDef::new(PurgeRows::KeyTo).text())
        .col(ColumnDef::new(PurgeRows::Function).text())
        .col(ColumnDef::new(PurgeRows::Cause).text().not_null())
        .col(ColumnDef::new(PurgeRows::TombstoneId).uuid())
        .index(
            Index::create()
                .name("purge_rows_tombstone_id_key")
                .col(PurgeRows::TombstoneId)
                .unique(),
        )
        .col(
            ColumnDef::new(PurgeRows::DueAt)
                .timestamp_with_time_zone()
                .not_null(),
        )
        .col(ColumnDef::new(PurgeRows::Claim).big_integer())
        .col(ColumnDef::new(PurgeRows::ClaimedUntil).timestamp_with_time_zone())
        .col(ColumnDef::new(PurgeRows::Attempts).integer().not_null())
        .col(ColumnDef::new(PurgeRows::Progress).json_binary())
        .col(ColumnDef::new(PurgeRows::DoneAt).timestamp_with_time_zone())
        .col(
            ColumnDef::new(PurgeRows::CreatedAt)
                .timestamp_with_time_zone()
                .not_null(),
        )
        .col(
            ColumnDef::new(PurgeRows::UpdatedAt)
                .timestamp_with_time_zone()
                .not_null(),
        )
        .check((
            Alias::new("purge_rows_scope_kind_check"),
            Expr::col(PurgeRows::ScopeKind).is_in(PURGE_KINDS),
        ))
        .check((
            Alias::new("purge_rows_class_check"),
            Expr::col(PurgeRows::Class).is_in(["day", "hour"]),
        ))
        .check((
            Alias::new("purge_rows_cause_check"),
            Expr::col(PurgeRows::Cause).is_in(["bytes", "deletion", "erasure", "removal"]),
        ))
        .check((Alias::new("purge_rows_bytes_check"), bytes_shape()))
        .to_owned()
}

fn tombstone_entry_index() -> IndexCreateStatement {
    Index::create()
        .name("erasure_tombstones_entry_id_id_idx")
        .table(ErasureTombstones::Table)
        .col(ErasureTombstones::EntryId)
        .col(ErasureTombstones::Id)
        .to_owned()
}

fn erasure_indexes() -> Vec<IndexCreateStatement> {
    use ErasureTombstones as T;
    use PurgeRows as P;

    vec![
        Index::create()
            .name("erasure_entries_created_at_idx")
            .table(ErasureEntries::Table)
            .col(ErasureEntries::CreatedAt)
            .and_where(Expr::col(ErasureEntries::JournaledAt).is_null())
            .to_owned(),
        tombstone_entry_index(),
        Index::create()
            .name("erasure_tombstones_cause_scope_kind_scope_id_key")
            .table(T::Table)
            .col(T::Cause)
            .col(T::ScopeKind)
            .col(T::ScopeId)
            .unique()
            .to_owned(),
        Index::create()
            .name("erasure_tombstones_scope_kind_scope_id_idx")
            .table(T::Table)
            .col(T::ScopeKind)
            .col(T::ScopeId)
            .to_owned(),
        Index::create()
            .name("erasure_tombstones_tenant_id_created_at_idx")
            .table(T::Table)
            .col(T::TenantId)
            .col(T::CreatedAt)
            .to_owned(),
        Index::create()
            .name("erasure_tombstones_created_at_id_idx")
            .table(T::Table)
            .col(T::CreatedAt)
            .col(T::Id)
            .to_owned(),
        Index::create()
            .name("purge_rows_parent_id_idx")
            .table(P::Table)
            .col(P::ParentId)
            .to_owned(),
        Index::create()
            .name("purge_rows_class_due_at_id_idx")
            .table(P::Table)
            .col(P::Class)
            .col(P::DueAt)
            .col(P::Id)
            .and_where(Expr::col(P::DoneAt).is_null())
            .to_owned(),
        Index::create()
            .name("purge_rows_location_key")
            .table(P::Table)
            .col(P::Location)
            .unique()
            .and_where(Expr::col(P::Cause).eq("bytes"))
            .to_owned(),
    ]
}

fn bytes_shape() -> Expr {
    Expr::col(PurgeRows::Cause)
        .eq("bytes")
        .and(Expr::col(PurgeRows::ScopeKind).eq("location"))
        .and(Expr::col(PurgeRows::ScopeId).is_null())
        .and(Expr::col(PurgeRows::Location).is_not_null())
        .or(Expr::col(PurgeRows::Cause)
            .ne("bytes")
            .and(Expr::col(PurgeRows::ScopeKind).ne("location"))
            .and(Expr::col(PurgeRows::ScopeId).is_not_null())
            .and(Expr::col(PurgeRows::Location).is_null()))
}
