use sea_orm_migration::prelude::*;

use super::identifiers::{SpaceAgentFile as File, SpaceAgentFileVersion as Version};

const OFFICE_EXTENSIONS: &[&str] = &[
    "%.doc", "%.docx", "%.odt", "%.fodt", "%.rtf", "%.ppt", "%.pptx", "%.odp", "%.fodp", "%.xls",
    "%.xlsx", "%.ods", "%.fods",
];

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let lower_name = Func::lower(Expr::col((File::Table, File::FileName)));
        let extension = OFFICE_EXTENSIONS.iter().fold(Condition::any(), |any, ext| {
            any.add(lower_name.clone().like(*ext))
        });
        let office_file = Query::select()
            .expr(Expr::val(1))
            .from(File::Table)
            .and_where(
                Expr::col((File::Table, File::TenantId))
                    .equals((Version::Table, Version::TenantId)),
            )
            .and_where(
                Expr::col((File::Table, File::SpaceId)).equals((Version::Table, Version::SpaceId)),
            )
            .and_where(Expr::col((File::Table, File::Id)).equals((Version::Table, Version::FileId)))
            .and_where(Expr::col((File::Table, File::FileName)).is_not_null())
            .cond_where(extension)
            .to_owned();
        let stmt = Query::update()
            .table(Version::Table)
            .value(Version::TextVisibilityVerified, true)
            .and_where(Expr::col(Version::Scanned).eq(true))
            .and_where(Expr::col(Version::TextStorageKey).is_not_null())
            .and_where(Expr::col(Version::TextLines).is_null())
            .and_where(Expr::col(Version::TextVisibilityVerified).is_null())
            .and_where(Expr::exists(office_file))
            .to_owned();
        manager.get_connection().execute(&stmt).await?;
        Ok(())
    }
}
