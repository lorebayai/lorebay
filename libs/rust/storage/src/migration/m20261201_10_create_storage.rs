use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        // TODO(#343): create `scope_keys`, `erasure_entries`, `erasure_tombstones`, `purge_rows` and `erasure_journal_mark`.
        Ok(())
    }
}
