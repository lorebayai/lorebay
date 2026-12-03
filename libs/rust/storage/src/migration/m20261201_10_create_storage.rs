use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(scope_keys_table()).await?;
        for (name, column) in [
            ("scope_keys_tenant_id_idx", ScopeKeys::TenantId),
            ("scope_keys_space_id_idx", ScopeKeys::SpaceId),
        ] {
            manager
                .create_index(
                    Index::create()
                        .name(name)
                        .table(ScopeKeys::Table)
                        .col(column)
                        .to_owned(),
                )
                .await?;
        }
        // TODO(#343): create `erasure_entries`, `erasure_tombstones`, `purge_rows` and `erasure_journal_mark`.
        Ok(())
    }
}

const SCOPE_KINDS: [&str; 7] = [
    "account", "export", "file", "record", "space", "tenant", "version",
];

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
        .col(ColumnDef::new(ScopeKeys::WrappedKey).binary())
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
