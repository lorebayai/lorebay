use sea_orm::sea_query::Query;
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::timestamp_with_time_zone_null;

use super::identifiers::Member;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Member::Table)
                    .add_column(timestamp_with_time_zone_null(Member::AdmittedAt))
                    .to_owned(),
            )
            .await?;
        manager
            .get_connection()
            .execute(
                Query::update()
                    .table(Member::Table)
                    .value(Member::AdmittedAt, Expr::col(Member::CreatedAt))
                    .and_where(Expr::col(Member::AgentId).is_not_null())
                    .and_where(Expr::col(Member::State).eq("active")),
            )
            .await?;
        Ok(())
    }
}
