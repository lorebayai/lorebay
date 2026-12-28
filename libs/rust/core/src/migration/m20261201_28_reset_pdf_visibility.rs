use sea_orm_migration::prelude::*;

use super::identifiers::{SpaceAgentFileVersion as Version, SpaceFileText as Text};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Earlier checks only proved the text could be decoded.
        let verified_pdfs = Expr::col(Version::TextLines)
            .is_null()
            .and(Expr::col(Version::TextVisibilityVerified).eq(true));
        let versions = Query::select()
            .column(Version::Id)
            .from(Version::Table)
            .and_where(verified_pdfs.clone())
            .to_owned();
        manager
            .execute(
                Query::delete()
                    .from_table(Text::Table)
                    .and_where(Expr::col(Text::VersionId).in_subquery(versions))
                    .to_owned(),
            )
            .await?;
        manager
            .execute(
                Query::update()
                    .table(Version::Table)
                    .value(
                        Version::TextVisibilityVerified,
                        Expr::Keyword(Keyword::Null),
                    )
                    .value(Version::TextIndexedAt, Expr::Keyword(Keyword::Null))
                    .and_where(verified_pdfs)
                    .to_owned(),
            )
            .await
    }
}
