use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{text, timestamp_with_time_zone, uuid};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(UsersFileAccount::Table)
                    .col(text(UsersFileAccount::Name))
                    .col(uuid(UsersFileAccount::AccountId))
                    .col(timestamp_with_time_zone(UsersFileAccount::CreatedAt))
                    .primary_key(
                        Index::create()
                            .name("lorebayd_users_file_account_pkey")
                            .col(UsersFileAccount::Name),
                    )
                    .check((
                        "lorebayd_users_file_account_name_check",
                        Expr::from(
                            Func::cust(Alias::new("length")).arg(Expr::col(UsersFileAccount::Name)),
                        )
                        .between(1, 63),
                    ))
                    .to_owned(),
            )
            .await
    }
}

#[derive(Clone, Copy, DeriveIden)]
enum UsersFileAccount {
    AccountId,
    CreatedAt,
    Name,
    #[sea_orm(iden = "lorebayd_users_file_account")]
    Table,
}
