use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer_null, boolean, json_binary, text, timestamp_with_time_zone, uuid,
};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let mut table = Table::create();
        table
            .table(ServerSetting::Table)
            .col(uuid(ServerSetting::Id))
            .col(boolean(ServerSetting::Singleton))
            .col(json_binary(ServerSetting::SpaceCreators))
            .col(json_binary(ServerSetting::OwnerlessTakers))
            .col(timestamp_with_time_zone(ServerSetting::CreatedAt))
            .col(timestamp_with_time_zone(ServerSetting::UpdatedAt))
            .primary_key(
                Index::create()
                    .name("server_setting_pkey")
                    .col(ServerSetting::Id),
            )
            .index(
                Index::create()
                    .name("server_setting_singleton_key")
                    .col(ServerSetting::Singleton)
                    .unique(),
            )
            .check((
                "server_setting_singleton_check",
                Expr::col(ServerSetting::Singleton).eq(true),
            ));
        for (column, name) in [
            (ServerSetting::MaxSpaces, "server_setting_max_spaces_check"),
            (
                ServerSetting::MaxAgentsPerPerson,
                "server_setting_max_agents_per_person_check",
            ),
            (
                ServerSetting::MaxStorage,
                "server_setting_max_storage_check",
            ),
        ] {
            table.col(big_integer_null(column)).check((
                name,
                Expr::col(column).is_null().or(Expr::col(column).gte(0)),
            ));
        }
        manager.create_table(table).await?;
        manager.create_table(server_reset()).await
    }
}

/// The configured resets a start has applied, one row per username.
fn server_reset() -> TableCreateStatement {
    Table::create()
        .table(ServerReset::Table)
        .col(text(ServerReset::Username))
        .col(timestamp_with_time_zone(ServerReset::CreatedAt))
        .primary_key(
            Index::create()
                .name("server_reset_pkey")
                .col(ServerReset::Username),
        )
        .check((
            "server_reset_username_check",
            Expr::from(Func::cust(Alias::new("length")).arg(Expr::col(ServerReset::Username)))
                .between(1, 63),
        ))
        .to_owned()
}

#[derive(Clone, Copy, DeriveIden)]
enum ServerReset {
    CreatedAt,
    Table,
    Username,
}

#[derive(Clone, Copy, DeriveIden)]
enum ServerSetting {
    CreatedAt,
    Id,
    MaxAgentsPerPerson,
    MaxSpaces,
    MaxStorage,
    OwnerlessTakers,
    Singleton,
    SpaceCreators,
    Table,
    UpdatedAt,
}
